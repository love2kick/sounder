use std::time::{Duration, SystemTime};

use super::cache::trim_cache;
use super::*;
use crate::mcp::Answer;
use serde_json::json;
use std::path::PathBuf;

#[test]
fn two_answers_in_one_second_keep_both_pictures() {
    let dir = sounder_test_dir::TestDir::new("picture-test");
    let answer = |png: u8| finish(Ok((json!({}), vec![("tone".into(), vec![png])])), &dir);
    let files: Vec<PathBuf> = [1, 2]
        .into_iter()
        .map(|png| match answer(png) {
            Answer::Pictures(value, _) => {
                PathBuf::from(value["pictures"][0]["file"].as_str().unwrap())
            }
            other => panic!("{other:?}"),
        })
        .collect();
    assert_ne!(files[0], files[1]);
    assert_eq!(std::fs::read(&files[0]).unwrap(), [1]);
    assert_eq!(std::fs::read(&files[1]).unwrap(), [2]);
}

#[test]
fn the_cache_keeps_the_newest_files_under_the_size_limit() {
    let dir = sounder_test_dir::TestDir::new("cache-test");
    let start = SystemTime::now() - Duration::from_secs(100);
    for k in 0..4_u64 {
        let path = dir.join(format!("cache-{k}.wav"));
        std::fs::write(&path, vec![0_u8; 1_000]).unwrap();
        let file = std::fs::File::options().append(true).open(&path).unwrap();
        file.set_modified(start + Duration::from_secs(k)).unwrap();
    }
    std::fs::write(dir.join("other.wav"), [0_u8; 10]).unwrap();
    // 2500 bytes keep the two newest files of 1000 bytes.
    trim_cache(&dir, 10, 2_500);
    let left = |name: &str| dir.join(name).is_file();
    assert!(!left("cache-0.wav") && !left("cache-1.wav"));
    assert!(left("cache-2.wav") && left("cache-3.wav") && left("other.wav"));
    // A clear removes only the cache files.
    trim_cache(&dir, 0, 0);
    assert!(!left("cache-3.wav") && left("other.wav"));
}
