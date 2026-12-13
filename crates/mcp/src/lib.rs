//! qymcad-mcp: the MCP stdio server. Protocol and tool definitions only; all modelling is in `qymcad-engine`.

pub mod calllog;
pub mod tools;
pub mod transport;

use std::path::PathBuf;

/// Guidance sent to the client in `initialize` (`instructions`): how to model with these tools.
pub fn instructions(app_note: &str) -> String {
    format!(
        "qymcad-mcp builds native, parametric QymCAD parts (.qcad) headlessly. Units: mm, degrees.\n\
         The user opens the file in the QymCAD app with File > Open (QymCAD {ver}; other releases may not read it). {app_note}\n\
         Every feature is atomic: on error nothing changes and the message says why. Objects can be referred to \
         by id or by the name given at creation.\n\
         Objects and arrays may also be sent as JSON strings where the argument schema expects structured values; keep strings inside opaque selection/axis objects literal.\n\
         Workflow: doc_new -> param_set for every dimension the user may change (names are case-sensitive) -> \
         sketch_create on \"XY\"/\"XZ\"/\"YZ\", a datum plane or a face -> sketch_add rect/circle/circle_tangent/line/polyline/spline/arc/ellipse/ellipse_arc/\
         polygon/slot using expressions like \"w\" or \"-hx\" (a formula position may not be 0 or change sign on later edits; fully dimensioned; sketch_constrain adds constraints \
         and dimensions between ids from sketch_info) -> extrude (op add/cut/intersect; direction relative to the sketch normal: XY +Z, \
         XZ -Y, YZ +X; optional down is an independent second-side length, >1e-9 when created: normal [-down,height], reverse [-height,down]; excludes symmetric/through; QymCAD 0.2 keeps both lengths signed on later edits, as the app does: a negative height goes to the other side, a negative down lifts the body off the sketch plane) -> doc_info to check bodies (volume, bbox), errors, warnings -> doc_save to a .qcad path.\n\
         Use batch for 1-200 predictable modelling steps with one undo entry and whole-batch rollback; use single calls when topology ids, sketch_info, selections or a render must be inspected between steps.\n\
         Assemblies: rename the initial Part with target:{{part:id}}, then part_new creates and activates root-child Parts; part_select chooses a Part or {{root:true}} for assembly navigation (not an undo step, not saved). Build each multi-body Part locally. part_place replaces free ungrounded Part placement; ground fixes the carcass. joint_create connects planar face anchors on two Parts with Rigid or Slider, or straight edges with Revolute; with nothing grounded A's Part is grounded, as in the app. Slider requires axis:{{base_plane:\"XZ\"}} for -Y travel; choose mode as_built to retain the existing pose or align to mate frames. joint_set offset is absolute millimetres (number or native formula); zero closes to slot zero. Formulas reassert after app dragging on regeneration; release:\"offset\" clears formula and drive and keeps the reached pose. assembly_info reports mechanism health, drives, limits and placements; joint_delete removes an attachment. Parts/joints have typed id/name references, undo and batch support. part_instance makes the app's clone of a Part (follows the source; model only in the source); part_copy makes the app's independent deep copy of a multi-body Part (global parameters still drive both). part_delete is the app's tree Delete of a Part (its joints go with it). joint_limits sets the app's limits of a free slot (number/formula, null clears); a number past a limit is refused, a formula or a narrowed limit is held there and reported as clamped. A door hinge is joint_create kind:\"revolute\" with a:{{body,edge}}, b:{{body,edge}} on straight edges (mode as_built needs collinear edges; align snaps the door onto the hinge), then joint_set angle (degrees in (-180, 180]). Nested assemblies, other joint kinds and relations are excluded.\n\
         Sheets: a body with sheet:true is an open surface (faces, no solid; volume_mm3 0, area_mm2 is its surface). loft surface:true op:new_body, face_copy and offset_surface make one, stitch joins several, surface_replace puts one in place of faces of a solid, trim cuts one by a body (keep is Part-local), patch spans one over boundary edges; a QymCAD file may hold others. A tool without body takes the part's last solid, a sheet only when it is the document's only body; else pass body.\n\
         Geometry frames: topology/select directions and coordinates stay part-local. doc_info bodies report bbox_local, bbox_world and world_transform; legacy bbox has bbox_frame. Export/render apply Part world placement once. Body move changes local geometry; use part_place or joint_set for assembly motion.\n\
         Rectangles accept turn and centre/corner anchors. Rectangle turn is a number 0..180 degrees (no formula); ellipse turn 0..180 at creation; ellipse-arc endpoint angles are numbers strictly between 0 and 180. Polygon sides accept integral formulas in 3..=64. Use dimension_set to edit/name native sketch or feature dimensions; doc_info lists named_dimensions. Sketch-item dimensions take names too.\n\
         sketch_edit changes existing curves: op trim/extend/break (trim ties its new ends to the curves they lie on; extend and break leave the new end or split point free: tie it with sketch_constrain, or a later edit moves the curve without it), offset (distance stays a formula), corner (fillet by radius/chord/arc_length, chamfer symmetric/two_dist/dist_angle) and mirror_point (the copy follows its source). Its result lists created/removed ids, the size dimensions it made and any formula it removed.\n\
         sweep moves closed profile contours along a contour of another sketch or a chain of body edges; loft passes through closed section contours in order (sketches on plane_offset datums). extrude, revolve and sweep take profiles_at [[x, y], ...] to pick contours by points. hole takes face + offset [u, v] or sketch + optional points (all isolated ids only); sketch flip reverses drilling. Global/named sketch edits rebuild holes through persisted dependency metadata; unnamed in-app dimension edits leave holes stale.\n\
         thread cuts a native helix on one circular rim: give size or standard/nominal/pitch and required length. Default fit 0.2 is kept; where the pitch has no room for it QymCAD 0.2 moves the groove radially (radial_relief in the result). split cuts a body by a plane (XZ offset is +Y), reports every named piece and fixes their count. Use an explicit body after a split; export bodies:[piece] writes that piece alone.\n\
         sketch_add text uses fixed numeric height, at and angle; dimension_set height resizes it. Default Arial face 0 is /System/Library/Fonts/Supplemental/Arial.ttf; missing fonts or glyphs are errors. extrude defaults to every glyph outline with counters as holes. sketch_info lists texts; sketch_remove entity accepts a text id.\n\
         A pocket from the top: plane_offset {{base: \"XY\", dist: \"t\"}}, sketch on {{plane: id}}, extrude op cut \
         direction reverse. Holes: circles inside a rectangle in the same sketch become through holes when the \
         rectangle is extruded.\n\
                   render (view iso/top/front/...) returns a picture to check the shape; export writes STEP/STL/3MF/GLB/OBJ. For imported meshes, use import_mesh -> recognise -> topology/select/fillet/body_boolean/export.
\n\
         Finishing: topology lists the current body's faces and edges with persistent ids (re-read it after every \
         feature: each feature makes a new body). fillet/chamfer/hole/shell/push_face/draft/thicken take selections: ids, or \
         descriptions such as {{\"edges_of\": {{\"facing\": \"+z\"}}}} or {{\"along\": \"z\"}}; preview them with \
         select. revolve turns sketch contours about an axis; linear_array/circular_array/mirror copy the whole body.\n\
         A sketch coordinate keeps the sign it was created with: choose the origin so that a parametric coordinate \
         (e.g. \"t-20\") stays on one side of the axis for every value the user may set; an edit that would cross \
         zero is refused.",
        ver = qymcad_engine::QYMCAD_VERSION,
    )
}

/// Guidance with an optional local call-log path, leaving the original helper usable without logging.
pub fn instructions_with_log(app_note: &str, log_path: Option<&std::path::Path>) -> String {
    let text = instructions(app_note);
    let Some(path) = log_path else { return text };
    // Right after the opening lines: clients cut long instructions, and the end is what they drop.
    let (head, rest) = text.split_at(opening_len(&text));
    format!("{head}Call log of this server process (JSONL, for diagnosing problems): {}.\n{rest}", path.display())
}

/// Length of the first three lines (purpose, app version note, atomicity), newline included.
fn opening_len(text: &str) -> usize {
    text.match_indices('\n').nth(2).map_or(text.len(), |(i, _)| i + 1)
}

/// Compare the installed QymCAD.app with the pinned release (ADR 0003). Returns a note for the agent.
///
/// The bundle's Info.plist says only `0.1.0`; the release tag (`v0.1.0-dev.YYYYMMDD`) is embedded in the
/// executable (FINDINGS F-018), so we look for it there.
pub fn app_version_note() -> String {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    app_version_note_in(&[PathBuf::from("/Applications/QymCAD.app"), home.join("Applications/QymCAD.app")])
}

/// The largest app `Info.plist` and executable read for the version note (the 0.2 executable is about 50 MB).
const MAX_PLIST_BYTES: u64 = 1024 * 1024;
const MAX_APP_EXECUTABLE_BYTES: u64 = 512 * 1024 * 1024;

/// [`app_version_note`] over the given app bundles, first found first. The executable the plist names must be a single
/// file name inside `Contents/MacOS`; the plist and the executable are read only as regular files, not through a
/// symbolic link, within a size limit.
fn app_version_note_in(candidates: &[PathBuf]) -> String {
    for app in candidates {
        let Some(plist) = read_regular(&app.join("Contents/Info.plist"), MAX_PLIST_BYTES) else { continue };
        let Ok(plist) = String::from_utf8(plist) else { continue };
        let exe = plist_string(&plist, "CFBundleExecutable").unwrap_or_else(|| "qymcad".into());
        let mut parts = std::path::Path::new(&exe).components();
        let (Some(std::path::Component::Normal(exe)), None) = (parts.next(), parts.next()) else { continue };
        let Some(bin) = read_regular(&app.join("Contents/MacOS").join(exe), MAX_APP_EXECUTABLE_BYTES) else { continue };
        let found = embedded_release(&bin);
        let want = qymcad_engine::QYMCAD_VERSION;
        return match found {
            Some(v) if v == want => format!("Installed {} is {v}: matches.", app.display()),
            Some(v) => format!(
                "WARNING: installed {} is {v} but this server writes files for {want}; tell the user files may not open.",
                app.display()
            ),
            None => format!("Could not read the release of {}; this server writes files for {want}.", app.display()),
        };
    }
    "QymCAD.app was not found in /Applications or ~/Applications.".to_string()
}

/// The bytes of `path` if it is a regular file of at most `limit` bytes, not reached through a symbolic link at its
/// end; the open does not wait on a FIFO.
fn read_regular(path: &std::path::Path, limit: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > limit {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

/// The first `v<major>.<minor>.<patch>-dev.<8 digits>` tag embedded in an executable, without the `v`.
fn embedded_release(bin: &[u8]) -> Option<String> {
    let needle = b"-dev.";
    let mut from = 0;
    while let Some(pos) = bin[from..].windows(needle.len()).position(|w| w == needle) {
        let at = from + pos;
        let digits = bin.get(at + needle.len()..at + needle.len() + 8)?;
        let start = bin[..at].iter().rposition(|&c| c == b'v').filter(|&v| at - v <= 12);
        if let (true, Some(v)) = (digits.iter().all(u8::is_ascii_digit), start) {
            let head = &bin[v + 1..at];
            if !head.is_empty() && head.iter().all(|c| c.is_ascii_digit() || *c == b'.') {
                return std::str::from_utf8(&bin[v + 1..at + needle.len() + 8]).ok().map(str::to_string);
            }
        }
        from = at + 1;
    }
    None
}

/// The `<string>` following `<key>key</key>` in an XML plist.
fn plist_string(plist: &str, key: &str) -> Option<String> {
    let k = plist.find(&format!("<key>{key}</key>"))?;
    let rest = &plist[k..];
    let a = rest.find("<string>")? + "<string>".len();
    let b = rest[a..].find("</string>")?;
    Some(rest[a..a + b].trim().to_string())
}

#[cfg(test)]
#[path = "../../engine/src/test_scratch.rs"]
mod test_scratch;

#[cfg(test)]
mod tests {
    #[test]
    fn reads_a_plist_string() {
        let p = "<dict><key>CFBundleName</key><string>QymCAD</string><key>CFBundleShortVersionString</key>\n<string>0.1.0-dev.20261001</string></dict>";
        assert_eq!(super::plist_string(p, "CFBundleShortVersionString").as_deref(), Some("0.1.0-dev.20261001"));
        assert_eq!(super::plist_string(p, "Missing"), None);
    }

    /// U1 F6: the executable the plist names is one file name in `Contents/MacOS`, read only as a regular file; a path
    /// leaving that folder, an absolute path and a FIFO give no version note, and nothing waits.
    #[test]
    fn the_app_executable_is_one_regular_file_in_its_folder() {
        let root = crate::test_scratch::path("app-version-note");
        let tag = format!("v{}", qymcad_engine::QYMCAD_VERSION);
        let outside = root.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("bin"), &tag).unwrap();
        let app = |name: &str, exe: &str| {
            let app = root.join(name);
            std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
            let plist = format!("<dict><key>CFBundleExecutable</key><string>{exe}</string></dict>");
            std::fs::write(app.join("Contents/Info.plist"), plist).unwrap();
            app
        };
        let good = app("Good.app", "qymcad");
        std::fs::write(good.join("Contents/MacOS/qymcad"), &tag).unwrap();
        assert!(super::app_version_note_in(std::slice::from_ref(&good)).contains("matches"));
        let absolute = outside.join("bin").display().to_string();
        let fifo = app("Fifo.app", "qymcad");
        assert!(std::process::Command::new("mkfifo").arg(fifo.join("Contents/MacOS/qymcad")).status().unwrap().success());
        // R11-7: the executable is not a symbolic link, even to a good binary.
        let link = app("Link.app", "qymcad");
        std::os::unix::fs::symlink(good.join("Contents/MacOS/qymcad"), link.join("Contents/MacOS/qymcad")).unwrap();
        for bad in [app("Up.app", "../../../outside/bin"), app("Absolute.app", &absolute), fifo.clone(), link] {
            let (sent, got) = std::sync::mpsc::channel();
            let at = bad.clone();
            std::thread::spawn(move || sent.send(super::app_version_note_in(&[at])));
            let note = got.recv_timeout(std::time::Duration::from_secs(3)).expect("the note answers at once");
            assert!(!note.contains("matches") && !note.contains(" is "), "{}: {note}", bad.display());
        }
        // Unblock an open left waiting on the FIFO (without the fix) so that its thread ends.
        use std::os::unix::fs::OpenOptionsExt;
        let _ = std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(fifo.join("Contents/MacOS/qymcad"));
    }

    #[test]
    fn finds_the_embedded_release_tag() {
        let bin = b"\x00junk-dev.x\x00assertion failed: lenv0.1.0-dev.20261001d2949f0a72026-10-01macos";
        assert_eq!(super::embedded_release(bin).as_deref(), Some("0.1.0-dev.20261001"));
        assert_eq!(super::embedded_release(b"nothing here"), None);
    }

    #[test]
    fn optional_log_instructions_keep_original_helper_usable() {
        let note = "app note";
        assert_eq!(super::instructions_with_log(note, None), super::instructions(note));
        let path = std::path::Path::new("/tmp/test.jsonl");
        let sentence = "Call log of this server process (JSONL, for diagnosing problems): /tmp/test.jsonl.";
        let with_log = super::instructions_with_log(note, Some(path));
        assert_eq!(with_log.replacen(&format!("{sentence}\n"), "", 1), super::instructions(note));
        assert!(with_log.find(sentence).unwrap() < 1000, "the log path stays near the top");
    }

    /// Clients cut long instructions at about 2 KB: the app version warning must come first, not last.
    #[test]
    fn the_app_note_and_atomicity_lead_the_instructions() {
        let text = super::instructions("APP-NOTE");
        assert!(text.find("APP-NOTE").unwrap() < 500, "{}", &text[..600]);
        assert!(text.find("Every feature is atomic").unwrap() < 700);
    }
}
