use std::fs;
use std::path::Path;

use super::{interpreter, load};

fn temporary(text: &str) -> String {
    load(&format!("(require (ashly file))\n(require (ashly os))\n{text}"))
}

fn paths(shown: &str) -> Vec<String> {
    shown.split('"').skip(1).step_by(2).map(str::to_owned).collect()
}

#[test]
fn a_temporary_file_or_directory_is_new_empty_and_in_the_temporary_directory() {
    let text = "(let ((f (file:temporary-file)) (d (file:temporary-directory)) (e (file:temporary-file)))
                  (list (file:size f) (file:directory? d) (file:list d) (= f e) (= (file:parent f) os:temp-dir)
                        (= (file:parent d) os:temp-dir) (starts-with? (file:name f) \"ashly-\") (length (file:name d))))";
    assert_eq!(temporary(text), "(0 true () false true true true 22)");
}

#[cfg(unix)]
#[test]
fn only_the_user_reads_and_writes_a_temporary() {
    let text = "(list (get (file:info (file:temporary-file)) :permissions) (get (file:info (file:temporary-directory)) :permissions))";
    assert_eq!(temporary(text), "(384 448)");
}

#[test]
fn defer_removes_a_temporary_however_its_body_is_left() {
    let text = "(let ((made ()))
                  (try (let ((d (file:temporary-directory)))
                         (defer (file:remove d))
                         (set made d)
                         (error \"boom\"))
                       (fn (e kind) kind))
                  (file:directory? made))";
    assert_eq!(temporary(text), "false");
}

#[test]
fn temporaries_still_there_when_the_interpreter_is_dropped_are_removed() {
    let mut interpreter = interpreter();
    let text = "(require (ashly file))
                (for (n (range 1 100)) (let ((f (file:temporary-file))) (defer (file:remove f))))
                (let ((f (file:temporary-file)) (d (file:temporary-directory)) (moved (file:temporary-file)))
                  (file:write \"x\" (file:join d \"inner.txt\") 0)
                  (file:rename moved (string moved \"-kept\"))
                  (list f d moved (string moved \"-kept\")))";
    let made = paths(&interpreter.load(text).unwrap().to_string());
    let failed = interpreter.load("(list (file:temporary-file) (error \"boom\"))");
    assert!(failed.is_err());
    assert!(made.iter().all(|path| Path::new(path).parent().is_some()), "{made:?}");
    assert!(Path::new(&made[0]).is_file() && Path::new(&made[1]).join("inner.txt").is_file());
    drop(interpreter);
    assert!(!Path::new(&made[0]).exists() && !Path::new(&made[1]).exists() && !Path::new(&made[2]).exists());
    assert!(Path::new(&made[3]).is_file(), "a renamed temporary stays where it went");
    fs::remove_file(&made[3]).unwrap();
}

#[cfg(unix)]
#[test]
fn a_link_left_at_a_temporarys_path_is_removed_and_never_what_it_names() {
    let mut interpreter = interpreter();
    let made = paths(
        &interpreter.load("(require (ashly file)) (file:remove (file:temporary-directory))").unwrap().to_string(),
    );
    let kept = format!("{}-target", made[0]);
    fs::create_dir(&kept).unwrap();
    fs::write(format!("{kept}/inner.txt"), "x").unwrap();
    std::os::unix::fs::symlink(&kept, &made[0]).unwrap();
    drop(interpreter);
    assert!(fs::symlink_metadata(&made[0]).is_err(), "the link is removed");
    assert!(Path::new(&kept).join("inner.txt").is_file(), "what it names stays");
    fs::remove_dir_all(&kept).unwrap();
}
