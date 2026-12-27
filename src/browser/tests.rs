use super::*;

fn temp(name: &str) -> sounder_test_dir::TestDir {
    sounder_test_dir::TestDir::new(&format!("browser-{name}"))
}

fn plugin(id: &str, name: &str, instrument: bool) -> PluginInfo {
    PluginInfo {
        id: id.into(),
        name: name.into(),
        vendor: "Vendor".into(),
        version: "1.0".into(),
        path: PathBuf::from("/x.clap"),
        features: vec![
            if instrument {
                "instrument"
            } else {
                "audio-effect"
            }
            .into(),
        ],
        format: PluginFormat::Clap,
    }
}

#[test]
fn catalog_has_builtins_plugins_presets_kits_and_samples() {
    let input = ScanInput {
        plugins: vec![
            plugin("org.a.syn", "Syn", true),
            plugin("org.a.fx", "Fx", false),
        ],
        factory_presets: presets::factory_root(),
        user_presets: None,
        demo: crate::demo::find_dir(),
        impulses: None,
        folders: Vec::new(),
    };
    let catalog = scan(&input);
    // The racks are in the lists too.
    assert_eq!(catalog.category(Category::Instruments).count(), 7);
    assert_eq!(catalog.category(Category::MidiEffects).count(), 7);
    assert_eq!(
        catalog.category(Category::AudioEffects).count(),
        DeviceKind::ALL.len() + 1
    );
    let plugins: Vec<_> = catalog.category(Category::Plugins).collect();
    assert_eq!(plugins.len(), 2);
    let with_synth = scan(&ScanInput {
        plugins: vec![
            plugin("org.sounder.test.sine", "Sine", true),
            plugin("org.sounder.mono", "Mono", true),
        ],
        ..ScanInput::default()
    });
    // The Sounder synths are next to the built-in instruments, the test plugins are not.
    let mono = with_synth
        .category(Category::Instruments)
        .find(|e| e.name == "Mono")
        .unwrap();
    assert_eq!(mono.group, SOUNDER_SYNTHS);
    assert!(
        !with_synth
            .category(Category::Instruments)
            .any(|e| e.name == "Sine")
    );
    assert_eq!(category_title("fx"), "FX");
    assert_eq!(category_title("bass"), "Bass");
    assert_eq!(category_title(""), "");
    assert_eq!(
        plugins[1].item,
        BrowserItem::Instrument(InstrumentChoice::Plugin("org.a.syn".into()))
    );
    // Factory presets of the bundled synths and of the built-in devices.
    assert!(
        catalog
            .category(Category::Presets)
            .any(|e| e.group == "org.sounder.sketch")
    );
    assert!(
        catalog
            .category(Category::Presets)
            .any(|e| e.group == "Reverb")
    );
    // The presets of the synth have a subgroup for each category (the first tag).
    let bass = catalog
        .category(Category::Presets)
        .find(|e| e.name == "Sub bass")
        .unwrap();
    assert_eq!(bass.group, "Synth · Bass");
    assert!(catalog.category(Category::Kits).any(|e| e.name == "drums"));
    assert!(
        catalog
            .category(Category::Samples)
            .any(|e| e.name == "bass_sounder_120" && e.item.can_preview())
    );
    // The demo project file is not an entry.
    assert!(!catalog.entries.iter().any(|e| e.name == "demo"));
}

#[test]
fn user_folders_list_their_files_by_subfolder() {
    let root = temp("folder");
    fs::create_dir_all(root.join("loops/drums")).unwrap();
    fs::create_dir_all(root.join(".hidden")).unwrap();
    fs::write(root.join("loops/drums/Beat.WAV"), b"").unwrap();
    fs::write(root.join("Lead.mid"), b"").unwrap();
    fs::write(root.join("notes.txt"), b"").unwrap();
    fs::write(root.join(".hidden/x.wav"), b"").unwrap();
    fs::write(root.join("Mine.sounderkit"), b"").unwrap();
    let catalog = scan(&ScanInput {
        impulses: None,
        folders: vec![root.to_path_buf()],
        ..ScanInput::default()
    });
    let names: Vec<(&str, &str)> = catalog
        .category(Category::Folder(0))
        .map(|e| (e.name.as_str(), e.group.as_str()))
        .collect();
    // The files of one folder are together: the root first, then the subfolders.
    assert_eq!(names, [("Lead", ""), ("Mine", ""), ("Beat", "loops/drums")]);
    let lead = catalog.category(Category::Folder(0)).next().unwrap();
    assert!(!lead.item.can_preview());
    // The kit also shows in the kit category.
    assert!(catalog.category(Category::Kits).any(|e| e.name == "Mine"));
    // D109: a kit in two folders (the MCP roots can overlap) shows one time.
    let twice = scan(&ScanInput {
        impulses: None,
        folders: vec![root.to_path_buf(), root.to_path_buf()],
        ..ScanInput::default()
    });
    assert_eq!(twice.category(Category::Kits).count(), 1);
}

#[test]
fn files_keep_the_files_of_one_folder_together() {
    // D13: `/` sorts before `_`, so a sort of the full paths put
    // `audio/drums/clap.wav` between two files of `audio`.
    let root = temp("together");
    fs::create_dir_all(root.join("audio/drums")).unwrap();
    for file in [
        "audio/beat.wav",
        "audio/drums/clap.wav",
        "audio/drums_main.wav",
    ] {
        fs::write(root.join(file), b"").unwrap();
    }
    let names: Vec<_> = files(&root)
        .iter()
        .map(|p| {
            p.strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/")
        })
        .collect();
    assert_eq!(
        names,
        [
            "audio/beat.wav",
            "audio/drums_main.wav",
            "audio/drums/clap.wav"
        ]
    );
}

#[test]
fn search_needs_all_words_in_any_field() {
    let entry = Entry {
        name: "Round bass".into(),
        detail: "factory".into(),
        group: "Sketch".into(),
        category: Category::Presets,
        item: BrowserItem::Kit(PathBuf::from("x")),
        tags: vec!["dark".into()],
        badge: "VST3",
    };
    assert!(entry.matches("bass sketch"));
    assert!(entry.matches("vst3"), "the badge is searchable");
    assert!(entry.matches("ROUND"));
    assert!(entry.matches(""));
    assert!(entry.matches("dark bass"));
    assert!(!entry.matches("bass pad"));
}

#[test]
fn kinds_counts_tags_and_no_result_text() {
    let entry = |name: &str, category, item, tags: &[&str]| Entry {
        name: name.into(),
        detail: String::new(),
        group: String::new(),
        category,
        item,
        tags: tags.iter().map(|t| (*t).to_owned()).collect(),
        badge: "",
    };
    let preset = |name: &str, tags: &[&str]| {
        entry(
            name,
            Category::Presets,
            BrowserItem::Preset {
                device: "builtin.synth".into(),
                path: PathBuf::from(format!("/{name}")),
            },
            tags,
        )
    };
    let kit = BrowserItem::Kit(PathBuf::from("/k.sounderkit"));
    let catalog = Catalog {
        entries: vec![
            entry(
                "Arp",
                Category::MidiEffects,
                BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Arpeggiator)),
                &[],
            ),
            entry(
                "EQ",
                Category::AudioEffects,
                BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Eq)),
                &[],
            ),
            entry("Kit", Category::Kits, kit.clone(), &[]),
            entry("Kit", Category::Folder(0), kit, &[]),
            entry(
                "beat.mid",
                Category::Folder(0),
                BrowserItem::Sample(PathBuf::from("/beat.mid")),
                &[],
            ),
            preset("Deep", &["bass", "dark"]),
            preset("Wide", &["pad", "Dark"]),
        ],
        folders: vec![],
    };
    let kinds: Vec<Kind> = catalog.entries.iter().map(Entry::kind).collect();
    assert_eq!(
        kinds,
        [
            Kind::MidiEffect,
            Kind::AudioEffect,
            Kind::Kit,
            Kind::Kit,
            Kind::MidiFile,
            Kind::Preset,
            Kind::Preset
        ]
    );
    assert_eq!(catalog.frequent_tags(2), ["dark", "bass"]);
    assert_eq!(
        no_result_text("zz", &catalog.frequent_tags(3)),
        "No item for 'zz'. Try a tag: dark, bass, pad"
    );
    assert!(no_result_text("zz", &[]).contains("fewer"));
}

#[test]
fn keys_name_each_item() {
    let items = [
        BrowserItem::Instrument(InstrumentChoice::Builtin(InstrumentKind::Synth)),
        BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Eq)),
        BrowserItem::Effect(DeviceChoice::Plugin("org.x".into())),
        BrowserItem::Sample(PathBuf::from("/a.wav")),
    ];
    let keys: Vec<String> = items.iter().map(BrowserItem::key).collect();
    assert_eq!(
        keys,
        [
            "instrument:synth",
            "effect:eq",
            "plugin:org.x",
            "sample:/a.wav"
        ]
    );
    let names = [
        "sample:/kicks/Kick 1.5.wav",
        "preset:/x/Deep.preset",
        "effect:eq",
        "x",
    ];
    assert_eq!(names.map(key_name), ["Kick 1.5", "Deep", "eq", "x"]);
    let item = file_item(Path::new("/kicks/a.wav"));
    assert_eq!(item, Some(BrowserItem::Sample("/kicks/a.wav".into())));
    assert_eq!(file_item(Path::new("/kicks/a.txt")), None);
}
