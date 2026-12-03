use std::process::Command;

const DEEP: &str = "(reduce (fn (inner i) (list inner)) 1000000 ())";

#[test]
fn the_runner_shows_a_deep_list_on_its_own_stack_whatever_the_main_threads() {
    let shown = Command::new("sh")
        .args(["-c", "ulimit -s 1024 && exec \"$0\" -e \"$1\"", env!("CARGO_BIN_EXE_ashly"), DEEP])
        .output()
        .expect("sh runs");
    assert!(shown.status.success(), "{:?} {}", shown.status, String::from_utf8_lossy(&shown.stderr));
    let shown = String::from_utf8(shown.stdout).expect("ashly prints text");
    let depth = shown.find("...").expect("the list is shown shortened");
    assert!(shown == format!("{}...{}\n", "(".repeat(depth), ")".repeat(depth)), "not a shortened deep list");
}
