//! The linked file, end to end: commands added to `opendaw.md` are run by the program and
//! answered in the file, in order; a path outside the song is refused.

use std::path::Path;
use std::time::{Duration, Instant};

use opendaw::link::{pending, Follower, FILE};

#[test]
fn commands_in_the_file_are_run_and_answered() {
    let song = Path::new(env!("CARGO_TARGET_TMPDIR")).join("link-song");
    let _ = std::fs::remove_dir_all(&song);
    opendaw::starter::write(&song).unwrap();
    let mut follower = Follower::start(&song, Path::new(env!("CARGO_BIN_EXE_opendaw"))).unwrap();
    let file = song.join(FILE);
    let mut text = std::fs::read_to_string(&file).unwrap();
    assert!(text.starts_with("# openDAW, linked") && pending(&text).is_empty());
    text.push_str("opendaw check .\nopendaw measure . --node nonesuch\nopendaw render . -o /tmp/x.wav\nopendaw play .\n");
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
    assert_eq!(answers.len(), 4, "{done}");
    assert!(answers[0].starts_with("> opendaw check .\nno mistakes"), "{}", answers[0]);
    assert!(answers[1].contains("nonesuch"), "{}", answers[1]);
    assert!(answers[2].contains("not run") && answers[2].contains("/tmp/x.wav"), "{}", answers[2]);
    assert!(answers[3].contains("not run") && answers[3].contains("`play`"), "{}", answers[3]);
    assert!(
        !Path::new("/tmp/x.wav").exists()
            || std::fs::metadata("/tmp/x.wav").unwrap().modified().unwrap().elapsed().unwrap() > started.elapsed()
    );
    // Nothing is run twice: a new follower (the window opened again) finds everything answered.
    let mut again = Follower::start(&song, Path::new(env!("CARGO_BIN_EXE_opendaw"))).unwrap();
    assert_eq!(again.step().unwrap(), None);
    let _ = std::fs::remove_dir_all(&song);
}
