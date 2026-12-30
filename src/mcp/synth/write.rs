//! The tool `synth_patch_write`, and the same patches for `render_variants`.

use serde_json::{Value, json};

use super::owner_of;
use super::plan::plan;
use crate::controller::synth_edit::{SynthEdit, SynthOwner};
use crate::controller::{Controller, NoticeKind};
use crate::mcp::tools::synths::SynthWriteArgs;

/// The undo label of a write.
const WRITE_LABEL: &str = "Synth patch";

/// Give the answer of `synth_patch_write`.
///
/// # Errors
///
/// Gives all errors of the input with their paths, or the error of a part
/// that the controller refused. Then nothing changed.
pub fn write(c: &mut Controller, args: &SynthWriteArgs) -> Result<Value, String> {
    let owner = owner_of(args.track, args.device)?;
    let plan = plan(c, owner, &args.patch).map_err(|errors| {
        format!(
            "The patch has {} errors. Nothing changed.\n{}",
            errors.len(),
            errors.join("\n")
        )
    })?;
    let dry = args.dry_run.unwrap_or(false);
    let count = plan.changes.len();
    let summary = match (count, dry) {
        (0, _) => format!("No change: the {owner} has this state."),
        (_, true) => format!("Dry run: {count} changes are correct. Nothing changed."),
        (_, false) => format!("{count} changes on the {owner} in one undo step."),
    };
    if !dry && !plan.edit.is_empty() {
        c.apply_synth_edit(owner, plan.edit, WRITE_LABEL)?;
    }
    for text in plan.limits {
        c.notice(NoticeKind::Info, text);
    }
    Ok(json!({ "summary": summary, "changes": plan.changes, "dry_run": dry }))
}

/// Give the edits of the patches `values` (2 to 6 JSON patches) for
/// `render_variants`: a label and the edit of each. A patch can have a
/// `label` for people.
///
/// # Errors
///
/// Gives the errors of each patch with the variant number.
pub fn variant_edits(
    c: &mut Controller,
    owner: SynthOwner,
    values: &[Value],
) -> Result<Vec<(String, SynthEdit)>, String> {
    let mut limits = Vec::new();
    let edits = values
        .iter()
        .enumerate()
        .map(|(i, value)| {
            let plan = plan(c, owner, value)
                .map_err(|errors| format!("Variant {}: {}", i + 1, errors.join("; ")))?;
            let label = value
                .get("label")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| match plan.changes.as_slice() {
                    [] => "no change".to_owned(),
                    [one] => one.clone(),
                    [one, rest @ ..] => format!("{one} and {} more", rest.len()),
                });
            limits.extend(plan.limits);
            Ok((label, plan.edit))
        })
        .collect::<Result<Vec<_>, String>>()?;
    for text in limits {
        c.notice(NoticeKind::Info, text);
    }
    Ok(edits)
}
