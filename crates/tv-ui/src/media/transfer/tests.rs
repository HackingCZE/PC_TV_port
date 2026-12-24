use super::*;
use std::os::unix::fs::symlink;
use std::time::{Duration, UNIX_EPOCH};
use tempfile::TempDir;

/// A folder with a source, `from`, and a target, `to`.
struct Place {
    from: PathBuf,
    to: PathBuf,
    _dirs: Vec<TempDir>,
}

fn place() -> Place {
    let dir = tempfile::tempdir().unwrap();
    let (from, to) = (dir.path().join("from"), dir.path().join("to"));
    fs::create_dir(&from).unwrap();
    fs::create_dir(&to).unwrap();
    Place {
        from,
        to,
        _dirs: vec![dir],
    }
}

/// The same with the target on another drive, where a move has to copy.
fn two_drives() -> Place {
    let mut place = place();
    let memory = tempfile::tempdir_in("/dev/shm").unwrap();
    let id = |path: &Path| fs::metadata(path).unwrap().dev();
    assert_ne!(id(&place.from), id(memory.path()), "/dev/shm is a drive");
    place.to = memory.path().to_owned();
    place._dirs.push(memory);
    place
}

fn write(path: &Path, text: &str) -> PathBuf {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    path.to_owned()
}

fn text(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap()
}

/// The names in a folder, those of unfinished copies too.
fn names(path: &Path) -> Vec<String> {
    let entries = fs::read_dir(path).unwrap();
    let mut names: Vec<_> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn transfer(
    items: &[PathBuf],
    to: &Path,
    moves: bool,
    answer: Option<Choice>,
) -> Result<Done, Fault> {
    let mut ask = |_: &Clash| answer.map(|choice| (choice, false));
    run(items, to, moves, &[], &mut ask, &mut |_| Ok(()))
}

fn copy(items: &[PathBuf], to: &Path) -> Result<Done, Fault> {
    let mut ask = |clash: &Clash| panic!("asked about {}", clash.name);
    run(items, to, false, &[], &mut ask, &mut |_| Ok(()))
}

fn done(items: usize, skipped: usize) -> Result<Done, Fault> {
    Ok(Done {
        items,
        skipped,
        left: 0,
    })
}

/// A folder with a file, a hidden file, a folder in it and a link that leads
/// out to `outside`.
fn album(place: &Place) -> (PathBuf, PathBuf) {
    let album = place.from.join("Album");
    write(&album.join("a.jpg"), "photo");
    write(&album.join(".note"), "hidden");
    write(&album.join("Summer/b.jpg"), "second photo");
    let outside = place.from.join("outside");
    write(&outside.join("keep.txt"), "keep");
    symlink(&outside, album.join("Summer/link")).unwrap();
    (album, outside)
}

fn assert_album(album: &Path) {
    assert_eq!(names(album), [".note", "Summer", "a.jpg"]);
    assert_eq!(names(&album.join("Summer")), ["b.jpg", "link"]);
    assert_eq!(text(album.join("a.jpg")), "photo");
    assert_eq!(text(album.join(".note")), "hidden");
    assert_eq!(text(album.join("Summer/b.jpg")), "second photo");
    let link = fs::symlink_metadata(album.join("Summer/link")).unwrap();
    assert!(link.is_symlink());
}

#[test]
fn a_copy_has_everything_and_leaves_the_source() {
    let place = place();
    let (album, outside) = album(&place);
    let photo = album.join("a.jpg");
    let time = UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let file = File::options().write(true).open(&photo).unwrap();
    file.set_modified(time).unwrap();
    fs::set_permissions(&photo, Permissions::from_mode(0o640)).unwrap();
    fs::set_permissions(album.join("Summer"), Permissions::from_mode(0o500)).unwrap();

    let film = write(&place.from.join("film.mkv"), &"x".repeat(3 * PART + 7));
    let mut shown = Vec::new();
    let mut step = |progress: &Progress| {
        shown.push((progress.done, progress.total, progress.name.to_owned()));
        Ok(())
    };
    let items = [album.clone(), film.clone()];
    let result = run(&items, &place.to, false, &[], &mut |_| None, &mut step);
    assert_eq!(result, done(2, 0));
    let total = 5 + 6 + 12 + 3 * PART as u64 + 7;
    assert!(shown.windows(2).all(|pair| pair[0].0 <= pair[1].0));
    assert_eq!(shown.last().unwrap(), &(total, total, "film.mkv".into()));

    assert_eq!(names(&place.to), ["Album", "film.mkv"]);
    assert_album(&place.to.join("Album"));
    assert_album(&album);
    assert_eq!(text(outside.join("keep.txt")), "keep");
    assert_eq!(text(place.to.join("film.mkv")), text(&film));
    let copy = fs::metadata(place.to.join("Album/a.jpg")).unwrap();
    assert_eq!(copy.modified().unwrap(), time);
    assert_eq!(copy.mode() & 0o777, 0o640);
    let summer = place.to.join("Album/Summer");
    assert_eq!(fs::metadata(&summer).unwrap().mode() & 0o777, 0o500);
    // Or the temporary folder cannot be deleted.
    for folder in [summer, album.join("Summer")] {
        fs::set_permissions(folder, Permissions::from_mode(0o700)).unwrap();
    }
}

#[test]
fn a_move_leaves_nothing_behind_and_does_not_follow_links() {
    for place in [place(), two_drives()] {
        let (album, outside) = album(&place);
        let result = transfer(std::slice::from_ref(&album), &place.to, true, None);
        assert_eq!(result, done(1, 0));
        assert_album(&place.to.join("Album"));
        assert_eq!(names(&place.to), ["Album"]);
        assert_eq!(names(&place.from), ["outside"]);
        assert_eq!(text(outside.join("keep.txt")), "keep");
    }
}

#[test]
fn a_copy_cut_short_changes_nothing() {
    let error = |kind: ErrorKind| move || io::Error::from(kind);
    let name = || "film.mkv".to_owned();
    let unplugged = || io::Error::from_raw_os_error(libc::EIO);
    type Make = Box<dyn Fn() -> io::Error>;
    let cases: [(Make, Fault); 5] = [
        (Box::new(error(ErrorKind::StorageFull)), Fault::Full(name())),
        (Box::new(unplugged), Fault::Gone(name())),
        (Box::new(error(ErrorKind::Interrupted)), Fault::Cancelled),
        (
            Box::new(error(ErrorKind::FileTooLarge)),
            Fault::TooLarge(name()),
        ),
        (
            Box::new(error(ErrorKind::PermissionDenied)),
            Fault::Failed(name()),
        ),
    ];
    for (error, fault) in cases {
        for moves in [false, true] {
            let place = two_drives();
            let new = "new".repeat(PART);
            let film = write(&place.from.join("film.mkv"), &new);
            let old = write(&place.to.join("film.mkv"), "old");
            let mut step = |progress: &Progress| {
                // The old file is there whole while the new one is written.
                assert_eq!(text(&old), "old");
                assert!(film.exists());
                if progress.done > PART as u64 {
                    return Err(error());
                }
                Ok(())
            };
            let mut ask = |_: &Clash| Some((Choice::Replace, false));
            let items = std::slice::from_ref(&film);
            let result = run(items, &place.to, moves, &[], &mut ask, &mut step);
            assert_eq!(result.as_ref(), Err(&fault));
            assert_eq!(text(&film), new);
            assert_eq!(text(&old), "old");
            assert_eq!(names(&place.to), ["film.mkv"]);
        }
    }
}

#[test]
fn a_folder_does_not_go_into_itself() {
    let place = place();
    let (album, _) = album(&place);
    symlink(album.join("Summer"), place.to.join("way back")).unwrap();
    for target in [
        album.clone(),
        album.join("Summer"),
        place.to.join("way back"),
    ] {
        for moves in [false, true] {
            let items = std::slice::from_ref(&album);
            assert_eq!(transfer(items, &target, moves, None), Err(Fault::Itself));
        }
    }
    assert_album(&album);
}

#[test]
fn a_clash_is_skipped_renamed_or_replaced() {
    for moves in [false, true] {
        for place in [place(), two_drives()] {
            let photo = write(&place.from.join("photo.jpg"), "new");
            let there = write(&place.to.join("photo.jpg"), "old");
            let items = std::slice::from_ref(&photo);
            let go = |choice| transfer(items, &place.to, moves, choice);

            assert_eq!(go(None), Err(Fault::Cancelled));
            assert_eq!(go(Some(Choice::Skip)), done(0, 1));
            assert_eq!((text(&photo), text(&there)), ("new".into(), "old".into()));

            assert_eq!(go(Some(Choice::Rename)), done(1, 0));
            assert_eq!(photo.exists(), !moves);
            assert_eq!(text(place.to.join("photo (2).jpg")), "new");
            write(&photo, "newest");
            assert_eq!(go(Some(Choice::Rename)), done(1, 0));
            assert_eq!(text(place.to.join("photo (3).jpg")), "newest");
            assert_eq!(text(&there), "old");

            write(&photo, "replaced");
            assert_eq!(go(Some(Choice::Replace)), done(1, 0));
            assert_eq!(photo.exists(), !moves);
            assert_eq!(text(&there), "replaced");
            assert_eq!(
                names(&place.to),
                ["photo (2).jpg", "photo (3).jpg", "photo.jpg"]
            );
        }
    }
}

#[test]
fn a_replaced_folder_or_link_goes_as_a_whole() {
    for moves in [false, true] {
        for place in [place(), two_drives()] {
            let (album, outside) = album(&place);
            write(&place.to.join("Album/old.jpg"), "old");
            symlink(&outside, place.to.join("Album/way out")).unwrap();
            let items = std::slice::from_ref(&album);
            let result = transfer(items, &place.to, moves, Some(Choice::Replace));
            assert_eq!(result, done(1, 0));
            assert_eq!(names(&place.to), ["Album"]);
            assert_album(&place.to.join("Album"));
            assert_eq!(album.exists(), !moves);

            // The link is replaced, not the file that it leads to.
            let song = write(&place.from.join("song.mp3"), "song");
            symlink(outside.join("keep.txt"), place.to.join("song.mp3")).unwrap();
            let items = std::slice::from_ref(&song);
            let result = transfer(items, &place.to, moves, Some(Choice::Replace));
            assert_eq!(result, done(1, 0));
            assert!(!place.to.join("song.mp3").is_symlink());
            assert_eq!(text(place.to.join("song.mp3")), "song");
            assert_eq!(text(outside.join("keep.txt")), "keep");
        }
    }
}

#[test]
fn one_answer_can_serve_all_others() {
    let place = place();
    let items: Vec<_> = ["a", "b", "c"]
        .map(|name| {
            write(&place.to.join(name), "old");
            write(&place.from.join(name), "new")
        })
        .into();
    let mut asked = Vec::new();
    let mut ask = |clash: &Clash| {
        asked.push((clash.name.to_owned(), clash.more));
        Some(match clash.name {
            "a" => (Choice::Skip, false),
            _ => (Choice::Replace, true),
        })
    };
    let result = run(&items, &place.to, false, &[], &mut ask, &mut |_| Ok(()));
    assert_eq!(result, done(2, 1));
    assert_eq!(asked, [("a".into(), true), ("b".into(), true)]);
    let now = ["a", "b", "c"].map(|name| text(place.to.join(name)));
    assert_eq!(now, ["old", "new", "new"]);
}

#[test]
fn what_was_just_brought_is_not_replaced() {
    let place = place();
    let items = ["a", "b"].map(|name| write(&place.from.join(name), name));
    // As on a drive that takes both names for one: "b" is there as soon as "a".
    let mut step = |progress: &Progress| {
        if progress.name == "b" && progress.done == 1 {
            fs::hard_link(place.to.join("a"), place.to.join("b"))?;
        }
        Ok(())
    };
    let mut ask = |clash: &Clash| {
        assert!(!clash.replaceable);
        Some((Choice::Rename, false))
    };
    let result = run(&items, &place.to, true, &[], &mut ask, &mut step);
    assert_eq!(result, done(2, 0));
    assert_eq!(text(place.to.join("a")), "a");
    assert_eq!(text(place.to.join("b (2)")), "b");
}

#[test]
fn in_its_own_folder_a_copy_gets_a_name_and_a_move_does_nothing() {
    let place = place();
    let (album, _) = album(&place);
    let photo = write(&place.from.join("v1.2.tar"), "photo");
    let items = [album.clone(), photo.clone()];
    assert_eq!(copy(&items, &place.from), done(2, 0));
    assert_album(&place.from.join("Album (2)"));
    assert_eq!(text(place.from.join("v1.2 (2).tar")), "photo");
    let before = names(&place.from);
    assert_eq!(transfer(&items, &place.from, true, None), done(0, 2));
    assert_eq!(names(&place.from), before);
    assert_album(&album);
    // The same through a link to the folder.
    symlink(&place.from, place.to.join("link")).unwrap();
    let result = transfer(&items, &place.to.join("link"), true, None);
    assert_eq!(result, done(0, 2));
    assert_album(&album);
}

#[test]
fn a_folder_that_holds_the_item_or_has_to_stay_is_not_replaced() {
    let place = place();
    let inner = place.to.join("Trip/Trip");
    write(&inner.join("a.jpg"), "photo");
    let videos = place.to.join("Videos");
    write(&videos.join("film.mkv"), "film");
    let other = place.from.join("Videos");
    write(&other.join("clip.mkv"), "clip");
    for (item, there) in [(&inner, place.to.join("Trip")), (&other, videos.clone())] {
        for moves in [false, true] {
            // Even an answer that was not offered does not replace it.
            let mut ask = |clash: &Clash| {
                assert!(clash.folder && !clash.replaceable);
                Some((Choice::Replace, true))
            };
            let items = std::slice::from_ref(item);
            let fixed = [videos.join("film.mkv")];
            let result = run(items, &place.to, moves, &fixed, &mut ask, &mut |_| Ok(()));
            assert_eq!(result, Err(Fault::Cancelled));
            assert!(there.exists() && item.exists());
        }
    }
    assert_eq!(text(inner.join("a.jpg")), "photo");
    assert_eq!(text(videos.join("film.mkv")), "film");
}

#[test]
fn what_changes_during_a_move_stays() {
    let place = two_drives();
    let folder = place.from.join("Trip");
    let film = write(&folder.join("film.mkv"), &"x".repeat(2 * PART));
    write(&folder.join("a.jpg"), "photo");
    // A file comes into the folder. It was not copied, so it is not deleted.
    let late = folder.join("late.jpg");
    let mut step = |_: &Progress| {
        write(&late, "late");
        Ok(())
    };
    // The list of what to copy is made before the first step.
    let items = std::slice::from_ref(&folder);
    let result = run(items, &place.to, true, &[], &mut |_| None, &mut step);
    assert_eq!(result, Err(Fault::Kept("Trip".into())));
    assert_eq!(names(&folder), ["late.jpg"]);
    assert_eq!(text(&late), "late");
    assert_eq!(names(&place.to.join("Trip")), ["a.jpg", "film.mkv"]);

    // A file that grows meanwhile is not taken for a complete one.
    write(&film, &"y".repeat(2 * PART));
    let mut step = |progress: &Progress| {
        if progress.done == PART as u64 {
            let mut file = OpenOptions::new().append(true).open(&film)?;
            file.write_all(b"more")?;
        }
        Ok(())
    };
    let items = std::slice::from_ref(&film);
    let result = run(items, &place.to, true, &[], &mut |_| None, &mut step);
    assert_eq!(result, Err(Fault::Failed("film.mkv".into())));
    assert_eq!(text(&film).len(), 2 * PART + 4);
    assert_eq!(names(&place.to), ["Trip"]);
}

#[test]
fn a_target_that_goes_away_is_an_unplugged_drive() {
    let place = two_drives();
    let film = write(&place.from.join("film.mkv"), &"x".repeat(2 * PART));
    let mut step = |progress: &Progress| {
        if progress.done == PART as u64 {
            fs::remove_dir_all(&place.to)?;
        }
        Ok(())
    };
    let items = std::slice::from_ref(&film);
    let result = run(items, &place.to, true, &[], &mut |_| None, &mut step);
    assert_eq!(result, Err(Fault::Gone("film.mkv".into())));
    assert_eq!(text(&film).len(), 2 * PART);
    // And the source's drive.
    let gone = [place.from.join("missing.mkv")];
    let result = copy(&gone, &place.from);
    assert_eq!(result, Err(Fault::Gone("missing.mkv".into())));
}
