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
fn the_same_name_in_other_letters_is_not_replaced_after_it_was_brought() {
    let place = place();
    let items = ["Film.mkv", "film.MKV"].map(|name| write(&place.from.join(name), name));
    // The driver of such a drive shows what "Film.mkv" is under both names, and
    // here with an inode number for each.
    write(&place.to.join("film.MKV"), "Film.mkv");
    let mut ask = |clash: &Clash| {
        assert_eq!((clash.name, clash.replaceable), ("film.MKV", false));
        Some((Choice::Rename, false))
    };
    let result = run(&items, &place.to, true, &[], &mut ask, &mut |_| Ok(()));
    assert_eq!(result, done(2, 0));
    let texts = ["Film.mkv", "film.MKV", "film (2).MKV"].map(|name| text(place.to.join(name)));
    assert_eq!(texts, ["Film.mkv", "Film.mkv", "film.MKV"]);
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
fn a_folder_is_not_replaced_by_a_link_that_is_in_it() {
    let place = place();
    let folder = place.to.join("Trip/2024");
    let photo = write(&folder.join("a.jpg"), "photo");
    let link = folder.join("Trip");
    symlink(&place.from, &link).unwrap();
    for moves in [false, true] {
        let mut ask = |clash: &Clash| {
            assert!(!clash.replaceable);
            None
        };
        let items = [link.clone(), photo.clone()];
        let result = run(&items, &place.to, moves, &[], &mut ask, &mut |_| Ok(()));
        assert_eq!(result, Err(Fault::Cancelled));
    }
    assert_eq!(text(photo), "photo");
}

#[test]
fn what_a_link_leads_to_is_not_replaced_by_the_link() {
    for name in ["Filmy", "Filmy/film.mkv"] {
        for moves in [false, true] {
            let place = place();
            let film = write(&place.to.join("Filmy/film.mkv"), "the only copy");
            let real = place.to.join(name);
            let target = real.parent().unwrap();
            let own = place.from.join(real.file_name().unwrap());
            let around = place.from.join("around");
            symlink(&place.to, &around).unwrap();
            // A link to it, one through another link, one in a folder, one with
            // other letters as FAT has them, and one to a file in it.
            let folder = |link: &Path| {
                fs::create_dir(&own).unwrap();
                symlink(link, own.join("link")).unwrap();
            };
            let other = place.to.join("filmy");
            let ways: [&dyn Fn(); 5] = [
                &|| symlink(&real, &own).unwrap(),
                &|| symlink(around.join(name), &own).unwrap(),
                &|| folder(&real),
                &|| {
                    fs::create_dir(&other).unwrap();
                    write(&other.join("film.mkv"), "other letters");
                    symlink(place.to.join(name.to_lowercase()), &own).unwrap();
                },
                &|| symlink(&film, &own).unwrap(),
            ];
            for way in ways {
                way();
                let items = std::slice::from_ref(&own);
                // The answer that was not offered.
                let result = transfer(items, target, moves, Some(Choice::Replace));
                assert_eq!(result, Err(Fault::Cancelled));
                assert_eq!(text(&film), "the only copy");
                assert!(!real.is_symlink() && own.symlink_metadata().is_ok());
                remove(&own).unwrap();
            }
        }
    }
}

#[test]
fn what_the_drive_cannot_hold_is_told_before_anything_is_copied() {
    // ext4 ends at 16 TB, where the memory takes a file of any size with a hole.
    let place = two_drives();
    let (from, to) = (&place.to, &place.from);
    let song = write(&from.join("a.mp3"), "song");
    let film = write(&from.join("Films/film.mkv"), "");
    let file = OpenOptions::new().write(true).open(film).unwrap();
    file.set_len(1 << 50).unwrap();
    let mut step = |progress: &Progress| match progress.done {
        0 => Ok(()),
        _ => Err(ErrorKind::Interrupted.into()),
    };
    let items = [song, from.join("Films")];
    let result = run(&items, to, false, &[], &mut |_| None, &mut step);
    assert_eq!(result, Err(Fault::TooLarge("film.mkv".into())));
    assert!(names(to).is_empty());
}

#[test]
fn a_name_is_tried_without_touching_what_has_it() {
    let place = place();
    write(&place.to.join("film.mkv"), "old");
    let node = |name: &str| Node {
        path: name.into(),
        kind: Kind::File,
        stamp: Stamp {
            len: 3,
            modified: (0, 0),
        },
    };
    let tried = |name: &str| {
        let tree = Tree {
            nodes: vec![node("film.mkv"), node(name)],
            drive: false,
        };
        check(&place.from, &tree, &place.to)
    };
    assert_eq!(tried("Dune: Part Two.mkv"), Ok(()));
    // One letter more than any drive takes, as there is no FAT here.
    let long = "x".repeat(256);
    assert_eq!(tried(&long), Err(Fault::Failed(long)));
    assert_eq!(names(&place.to), ["film.mkv"]);
    assert_eq!(text(place.to.join("film.mkv")), "old");
    // An empty file left by a power cut is swept like an unfinished copy.
    write(&place.to.join(part(u32::MAX)).join("film.mkv"), "");
    let song = write(&place.from.join("song.mp3"), "song");
    assert_eq!(copy(&[song], &place.to), done(1, 0));
    assert_eq!(names(&place.to), ["film.mkv", "song.mp3"]);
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

#[test]
fn special_files_are_left_and_keep_the_source_of_a_move() {
    let place = two_drives();
    let (album, _) = album(&place);
    let _socket = std::os::unix::net::UnixListener::bind(album.join("socket")).unwrap();
    let items = std::slice::from_ref(&album);
    let copied = Done {
        items: 1,
        skipped: 0,
        left: 1,
    };
    assert_eq!(copy(items, &place.to), Ok(copied));
    assert_album(&place.to.join("Album"));
    remove(&place.to.join("Album")).unwrap();
    let result = transfer(items, &place.to, true, None);
    assert_eq!(result, Err(Fault::Kept("Album".into())));
    fs::remove_file(album.join("socket")).unwrap();
    assert_album(&album);
    assert_album(&place.to.join("Album"));
}

#[test]
fn only_leftovers_of_a_copy_are_swept() {
    let place = place();
    let song = write(&place.from.join("song.mp3"), "song");
    // The process with the highest number there can be is not there.
    let old = part(u32::MAX);
    write(&place.to.join(&old).join("half.mkv"), "half");
    let keep = [part(1), ".pctv-1x.part".into(), ".pctv-01.part".into()];
    for name in &keep {
        write(&place.to.join(name), "keep");
    }
    assert_eq!(copy(&[song], &place.to), done(1, 0));
    let left = names(&place.to);
    assert!(!left.contains(&old));
    assert!(keep.iter().all(|name| left.contains(name)));
}

#[test]
fn a_leftover_that_forbids_writing_does_not_stop_the_next_copy() {
    let place = place();
    let song = write(&place.from.join("song.mp3"), "song");
    let old = place.to.join(part(u32::MAX));
    write(&old.join("Disc/half.mkv"), "half");
    for folder in [old.join("Disc"), old.clone()] {
        fs::set_permissions(folder, Permissions::from_mode(0o500)).unwrap();
    }
    assert_eq!(copy(&[song], &place.to), done(1, 0));
    assert_eq!(names(&place.to), ["song.mp3"]);
}

#[test]
fn a_rename_never_replaces() {
    let place = place();
    let a = write(&place.from.join("a"), "a");
    let b = write(&place.from.join("b"), "b");
    let error = rename_new(&a, &b).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::AlreadyExists);
    assert_eq!((text(&a), text(&b)), ("a".into(), "b".into()));
}

#[test]
fn deleting_stops_at_links_and_fixed_folders() {
    let place = place();
    let (album, outside) = album(&place);
    let photo = write(&place.from.join("photo.jpg"), "photo");
    let link = place.from.join("link");
    symlink(&outside, &link).unwrap();
    // A folder with one that has to stay in it stops all before the first goes.
    let fixed = [album.join("Summer")];
    let mut step = |_: &Progress| Ok(());
    let result = delete(&[photo.clone(), album.clone()], &fixed, &mut step);
    assert_eq!(result, Err(Fault::Fixed("Album".into())));
    assert_eq!(text(&photo), "photo");
    assert_album(&album);

    let mut step = |_: &Progress| Err(ErrorKind::Interrupted.into());
    let result = delete(std::slice::from_ref(&photo), &[], &mut step);
    assert_eq!(result, Err(Fault::Cancelled));
    assert!(photo.exists());

    let mut step = |_: &Progress| Ok(());
    assert_eq!(delete(&[photo, album, link], &[], &mut step), Ok(3));
    assert_eq!(names(&place.from), ["outside"]);
    assert_eq!(text(outside.join("keep.txt")), "keep");
}

#[test]
fn a_mounted_drive_is_neither_moved_nor_deleted() {
    // Only looked at, as the test must not depend on what is in it.
    if let Ok(tree) = scan(Path::new("/dev/shm")) {
        assert!(tree.drive);
    }
    let place = place();
    assert!(!scan(&place.from).unwrap().drive);
}

#[test]
#[ignore = "Needs PC_TV_TEST_SMALL, a folder on a drive with 1 to 20 MB free"]
fn a_full_drive_ends_a_move() {
    let place = place();
    let to = PathBuf::from(std::env::var_os("PC_TV_TEST_SMALL").unwrap());
    let before = names(&to);
    let film = write(&place.from.join("film.mkv"), &"x".repeat(30 * PART));
    let items = std::slice::from_ref(&film);
    let result = transfer(items, &to, true, Some(Choice::Replace));
    assert_eq!(result, Err(Fault::Full("film.mkv".into())));
    assert_eq!(text(&film).len(), 30 * PART);
    assert_eq!(names(&to), before);
}
