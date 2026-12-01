//! The linked file, end to end: a file outside the song is a terminal in the song's folder.
//! Commands added to it are done in the song and answered in the file, in order; nothing leaves
//! the song.

use std::path::Path;
use std::time::{Duration, Instant};

use plaindaw::link::{pending, Follower};

#[test]
fn a_linked_file_is_a_terminal_in_the_songs_folder() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("link");
    let _ = std::fs::remove_dir_all(&root);
    let (song, file) = (root.join("song"), root.join("shared/plaindaw.md"));
    plaindaw::starter::write(&song).unwrap();
    let program = Path::new(env!("CARGO_BIN_EXE_plaindaw"));
    let mut follower = Follower::start(&file, &song, program).unwrap();
    let mut text = std::fs::read_to_string(&file).unwrap();
    assert!(text.starts_with("# PlainDAW: a terminal") && pending(&text).is_empty());
    text.push_str(concat!(
        "ls -R\n",
        "cat > score/hook.pat <<'EOF'\nlength 2\n0 keys note C4 len 1\nEOF\n",
        "cat score/hook.pat\n",
        "plaindaw check .\n",
        "cat /etc/hostname\n",
        "plaindaw play .\n",
    ));
    std::fs::write(&file, &text).unwrap();
    let started = Instant::now();
    loop {
        follower.step().unwrap();
        let now = std::fs::read_to_string(&file).unwrap();
        if pending(&now).is_empty() && !follower.busy() {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(120), "not answered:\n{now}");
        std::thread::sleep(Duration::from_millis(20));
    }
    let done = std::fs::read_to_string(&file).unwrap();
    let answers: Vec<&str> = done.split("~~~answer\n").skip(1).collect();
    assert_eq!(answers.len(), 6, "{done}");
    assert!(answers[0].contains("nodes/\n") && answers[0].contains("score/song.pat"), "{}", answers[0]);
    assert!(answers[1].contains("wrote score/hook.pat (2 lines)"), "{}", answers[1]);
    assert_eq!(std::fs::read_to_string(song.join("score/hook.pat")).unwrap(), "length 2\n0 keys note C4 len 1\n");
    assert!(answers[2].contains("0 keys note C4 len 1"), "{}", answers[2]);
    assert!(answers[3].contains("no mistakes: 5 nodes, 5 patterns"), "{}", answers[3]);
    assert!(answers[4].contains("not run") && answers[4].contains("outside the song"), "{}", answers[4]);
    assert!(answers[5].contains("not run") && answers[5].contains("`plaindaw play`"), "{}", answers[5]);
    // New commands: what was answered goes, the file is short again.
    let answer = |file: &Path, follower: &mut Follower| loop {
        follower.step().unwrap();
        let now = std::fs::read_to_string(file).unwrap();
        if pending(&now).is_empty() && !follower.busy() {
            return now;
        }
        assert!(started.elapsed() < Duration::from_secs(120), "not answered:\n{now}");
        std::thread::sleep(Duration::from_millis(20));
    };
    let mut text = std::fs::read_to_string(&file).unwrap();
    text.push_str("cat score/hook.pat\n");
    std::fs::write(&file, &text).unwrap();
    let short = answer(&file, &mut follower);
    assert_eq!(short, format!("{}cat score/hook.pat\n~~~answer\nlength 2\n0 keys note C4 len 1\n~~~\n", plaindaw::link::header()));
    // Nothing runs twice: linked again (the window opened again), everything is answered.
    let mut again = Follower::start(&file, &song, program).unwrap();
    assert_eq!(again.step().unwrap(), None);
    let _ = std::fs::remove_dir_all(&root);
}
