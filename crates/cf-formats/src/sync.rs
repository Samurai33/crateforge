//! Conversion and sync logic shared by every adapter (docs/features/sync.md §2, §4–6): what a
//! target can hold, the per-target options (field mapping, cue policy, key and color formats),
//! converting our snapshot for a target, the diff shown before applying (SAFE-04), the checks
//! that block an export (SAFE-07) and the verification after writing (SAFE-02). Pure: no IO.

use std::collections::{BTreeMap, HashMap, HashSet};

use cf_core::key::parse_key;
use cf_core::snapshot::{CueKind, DjApp, SnapCue, SnapNode, SnapTrack, Snapshot};
use serde::{Deserialize, Serialize};
use specta::Type;

/// What a target app can store (sync.md §1 `Caps`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[allow(clippy::struct_excessive_bools)] // the contract mirrors sync.md `Caps`
#[serde(rename_all = "camelCase")]
pub struct Caps {
    pub max_hot_cues: u8,
    pub memory_cues: bool,
    pub stored_loops: bool,
    pub multi_grid: bool,
    pub smart_lists: bool,
}

/// Capabilities per app (Rekordbox XML: 8 hot + memory; Traktor: 8 hot, memory via HOTCUE -1).
/// Apps we have no adapter for yet get conservative values.
pub fn caps(app: DjApp) -> Caps {
    let (max_hot_cues, memory_cues, stored_loops, multi_grid, smart_lists) = match app {
        DjApp::Rekordbox | DjApp::Traktor => (8, true, true, true, false),
        DjApp::AppleMusic => (0, false, false, false, false),
        DjApp::Serato => (8, false, true, true, true),
        DjApp::Engine | DjApp::Mixxx => (8, false, true, false, false),
        DjApp::VirtualDj => (8, false, false, false, false),
    };
    Caps {
        max_hot_cues,
        memory_cues,
        stored_loops,
        multi_grid,
        smart_lists,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CuePolicy {
    Never,
    /// Default: only tracks the target has no cues for.
    IfTargetEmpty,
    MergeSlots,
    Overwrite,
}

/// Hot cues beyond the target's slots, or memory cues on a target without them (SYNC-11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum OverflowCues {
    Drop,
    /// To free hot slots from the end, then dropped.
    FreeHotSlots,
    /// Memory cue when the target has them, else dropped.
    ToMemory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum KeyFormat {
    Camelot,
    OpenKey,
    Musical,
    /// Camelot with a leading zero ("08A") for apps that sort keys as text (SYNC-16).
    CamelotPadded,
}

/// Where custom tags go on export (TAG-04 / SYNC-08).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum TagTarget {
    None,
    /// `#Vibe:Dark #Situation:Peak` appended to the comment.
    Comment,
    Grouping,
}

/// Per-target options, saved in `setting` per app (sync.md §4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncOptions {
    pub cue_policy: CuePolicy,
    pub overflow: OverflowCues,
    /// ANA-08: keep the target's grid when it has one.
    pub protect_grids: bool,
    pub key_format: KeyFormat,
    pub tags_to: TagTarget,
    /// SYNC-16: playlists/folders whose name starts with this are left out (empty = none).
    pub exclude_prefix: String,
    /// Mirror mode (deletes in the target). Off = Merge: never deletes (SAFE-01).
    pub mirror: bool,
}

impl Default for SyncOptions {
    fn default() -> Self {
        Self {
            cue_policy: CuePolicy::IfTargetEmpty,
            overflow: OverflowCues::ToMemory,
            protect_grids: true,
            key_format: KeyFormat::Camelot,
            tags_to: TagTarget::Comment,
            exclude_prefix: String::new(),
            mirror: false,
        }
    }
}

/// Counts of what an export would change in the target (the diff, SAFE-04).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlanSummary {
    pub tracks_added: u32,
    pub tracks_updated: u32,
    /// Mirror only.
    pub tracks_removed: u32,
    pub playlists_added: u32,
    pub playlists_updated: u32,
    pub playlists_removed: u32,
    pub cues_written: u32,
    /// Cues dropped or converted because the target can't hold them (SYNC-11), with reasons.
    pub cue_warnings: Vec<String>,
    /// Field names the target will recompute or can't store (e.g. `albumArtist` in Rekordbox XML).
    pub fields_lost: Vec<String>,
}

/// A problem that blocks an export (SAFE-07).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Blocker {
    /// Track `external_id` in our snapshot.
    pub track: String,
    /// i18n key, e.g. `sync.blockers.bpmRange`.
    pub reason: String,
}

/// What reading the target back found versus what we wrote (SAFE-02).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VerifyReport {
    pub ok: bool,
    /// i18n keys with counts, e.g. `sync.verify.trackCount`.
    pub mismatches: Vec<String>,
}

/// Whether we know how to write this version of a target safely (SAFE-06).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Support {
    Supported,
    /// Unknown version: read-only with a warning.
    Unknown,
}

/// SAFE-06 compatibility matrix for the file-based adapters.
pub fn version_support(app: DjApp, version: Option<&str>) -> Support {
    let supported = match app {
        DjApp::AppleMusic => true,
        DjApp::Rekordbox => version.is_some_and(|v| v.trim() == "1.0.0"),
        DjApp::Traktor => version.is_some_and(|v| {
            let digits: String = v.trim().chars().take_while(char::is_ascii_digit).collect();
            matches!(digits.parse::<u32>(), Ok(19 | 20))
        }),
        // The SQLite schema of the location (docs/formats/serato.md §10.8); `dbv2` = legacy only.
        DjApp::Serato => version
            .and_then(|v| v.trim().parse::<i64>().ok())
            .is_some_and(|v| crate::serato::SUPPORTED_SCHEMAS.contains(&v)),
        _ => false,
    };
    if supported {
        Support::Supported
    } else {
        Support::Unknown
    }
}

/// Custom tags as `#Category:Tag` words for the comment/grouping field (TAG-04). The caller
/// appends this to the field before [`convert`]. A tag with an empty category is `#Tag`.
pub fn tags_text(tags: &[(String, String)]) -> String {
    let words: Vec<String> = tags
        .iter()
        .filter(|(_, tag)| !tag.is_empty())
        .map(|(cat, tag)| {
            if cat.is_empty() {
                format!("#{tag}")
            } else {
                format!("#{cat}:{tag}")
            }
        })
        .collect();
    words.join(" ")
}

// ---------------------------------------------------------------------------------------------
// Identity helpers
// ---------------------------------------------------------------------------------------------

/// Match key of a track across snapshots: path (case-insensitive), else the streaming URI.
fn track_key(track: &SnapTrack) -> Option<String> {
    track
        .path
        .as_ref()
        .map(|p| p.to_lowercase())
        .or_else(|| track.stream_uri.as_ref().map(|u| format!("stream:{u}")))
}

fn keys_by_id(snap: &Snapshot) -> HashMap<&str, String> {
    snap.tracks
        .iter()
        .filter_map(|t| track_key(t).map(|k| (t.external_id.as_str(), k)))
        .collect()
}

/// One playlist or folder, flattened: `(lowercase folder path + name, is_folder, track keys)`.
type FlatNode = (String, bool, Vec<String>);

fn flatten(nodes: &[SnapNode], prefix: &str, ids: &HashMap<&str, String>, out: &mut Vec<FlatNode>) {
    for node in nodes {
        match node {
            SnapNode::Folder { name, children } => {
                let path = format!("{prefix}/{}", name.to_lowercase());
                out.push((path.clone(), true, Vec::new()));
                flatten(children, &path, ids, out);
            }
            SnapNode::Playlist { name, entries } => {
                let keys = entries
                    .iter()
                    .filter_map(|e| ids.get(e.as_str()).cloned())
                    .collect();
                out.push((format!("{prefix}/{}", name.to_lowercase()), false, keys));
            }
        }
    }
}

fn flat(snap: &Snapshot) -> BTreeMap<String, (bool, Vec<String>)> {
    flat_with(snap, &keys_by_id(snap))
}

fn flat_with(
    snap: &Snapshot,
    ids: &HashMap<&str, String>,
) -> BTreeMap<String, (bool, Vec<String>)> {
    let mut list = Vec::new();
    flatten(&snap.playlists, "", ids, &mut list);
    list.into_iter()
        .map(|(path, folder, keys)| (path, (folder, keys)))
        .collect()
}

fn tracks_by_key(snap: Option<&Snapshot>) -> HashMap<String, &SnapTrack> {
    snap.map(|s| {
        s.tracks
            .iter()
            .filter_map(|t| track_key(t).map(|k| (k, t)))
            .collect()
    })
    .unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// Cue conversion (SYNC-11)
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct Tally {
    dropped_hot: u32,
    dropped_memory: u32,
    to_memory: u32,
    to_free_slot: u32,
    loops_to_hot: u32,
}

impl Tally {
    /// i18n keys with counts, `sync.cueWarnings.<code>:<n>` (the UI pluralizes them).
    fn warnings(&self) -> Vec<String> {
        [
            ("hotDropped", self.dropped_hot),
            ("hotToMemory", self.to_memory),
            ("toFreeSlot", self.to_free_slot),
            ("memoryDropped", self.dropped_memory),
            ("loopsToHot", self.loops_to_hot),
        ]
        .into_iter()
        .filter(|(_, n)| *n > 0)
        .map(|(code, n)| format!("sync.cueWarnings.{code}:{n}"))
        .collect()
    }

    fn add(&mut self, other: &Self) {
        self.dropped_hot += other.dropped_hot;
        self.dropped_memory += other.dropped_memory;
        self.to_memory += other.to_memory;
        self.to_free_slot += other.to_free_slot;
        self.loops_to_hot += other.loops_to_hot;
    }
}

struct CueAcc {
    hot: BTreeMap<u8, SnapCue>,
    rest: Vec<SnapCue>,
    /// Overflow cues that take a free slot from the end (`FreeHotSlots`).
    from_end: Vec<SnapCue>,
    tally: Tally,
}

impl CueAcc {
    fn overflow_hot(&mut self, mut cue: SnapCue, caps: Caps, rule: OverflowCues) {
        match rule {
            OverflowCues::ToMemory if caps.memory_cues => {
                cue.kind = CueKind::Memory;
                cue.slot = None;
                self.tally.to_memory += 1;
                self.rest.push(cue);
            }
            OverflowCues::FreeHotSlots => self.from_end.push(cue),
            _ => self.tally.dropped_hot += 1,
        }
    }

    fn place(&mut self, cue: SnapCue, caps: Caps, rule: OverflowCues) {
        match (cue.kind, cue.slot) {
            (CueKind::Hot, Some(slot))
                if slot < caps.max_hot_cues && !self.hot.contains_key(&slot) =>
            {
                self.hot.insert(slot, cue);
            }
            (CueKind::Hot, Some(_)) => self.overflow_hot(cue, caps, rule),
            (CueKind::Memory, _) if !caps.memory_cues => {
                if rule == OverflowCues::FreeHotSlots {
                    self.from_end.push(cue);
                } else {
                    self.tally.dropped_memory += 1;
                }
            }
            _ => self.rest.push(cue),
        }
    }
}

/// Fits our cues to what the target can hold.
fn fit_cues(cues: &[SnapCue], caps: Caps, rule: OverflowCues, tally: &mut Tally) -> Vec<SnapCue> {
    if caps.max_hot_cues == 0 && !caps.memory_cues && !caps.stored_loops {
        return Vec::new(); // target stores no cues at all; reported in `fields_lost`
    }
    let max = caps.max_hot_cues;
    let mut acc = CueAcc {
        hot: BTreeMap::new(),
        rest: Vec::new(),
        from_end: Vec::new(),
        tally: Tally::default(),
    };
    let mut unslotted = Vec::new();
    for original in cues {
        let mut cue = original.clone();
        if cue.kind == CueKind::Loop && !caps.stored_loops {
            cue.kind = CueKind::Hot;
            cue.end_ms = None;
            cue.label = Some("LOOP".to_owned());
            acc.tally.loops_to_hot += 1;
        }
        if cue.kind == CueKind::Hot && cue.slot.is_none() {
            unslotted.push(cue);
        } else {
            acc.place(cue, caps, rule);
        }
    }
    for mut cue in unslotted {
        match (0..max).find(|s| !acc.hot.contains_key(s)) {
            Some(slot) => {
                cue.slot = Some(slot);
                acc.hot.insert(slot, cue);
            }
            None => acc.overflow_hot(cue, caps, rule),
        }
    }
    for mut cue in std::mem::take(&mut acc.from_end) {
        match (0..max).rev().find(|s| !acc.hot.contains_key(s)) {
            Some(slot) => {
                cue.kind = CueKind::Hot;
                cue.slot = Some(slot);
                cue.end_ms = None;
                acc.tally.to_free_slot += 1;
                acc.hot.insert(slot, cue);
            }
            None => acc.tally.dropped_hot += 1,
        }
    }
    tally.add(&acc.tally);
    let mut out: Vec<SnapCue> = acc.hot.into_values().collect();
    out.extend(acc.rest);
    out
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.0
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Applies the cue policy: which cues the target track ends up with, and how many are ours.
fn apply_policy(
    ours: Vec<SnapCue>,
    theirs: Option<&SnapTrack>,
    policy: CuePolicy,
) -> (Vec<SnapCue>, u32) {
    let their_cues: &[SnapCue] = theirs.map_or(&[], |t| t.cues.as_slice());
    match policy {
        CuePolicy::Never => (their_cues.to_vec(), 0),
        CuePolicy::IfTargetEmpty if !their_cues.is_empty() => (their_cues.to_vec(), 0),
        CuePolicy::IfTargetEmpty | CuePolicy::Overwrite => {
            let n = count(ours.len());
            (ours, n)
        }
        CuePolicy::MergeSlots => {
            let mut out = their_cues.to_vec();
            let mut added = 0;
            for cue in ours {
                let clash = their_cues.iter().any(|t| match cue.kind {
                    CueKind::Hot => t.kind == CueKind::Hot && t.slot == cue.slot,
                    kind => t.kind == kind && near(t.start_ms, cue.start_ms),
                });
                if !clash {
                    out.push(cue);
                    added += 1;
                }
            }
            (out, added)
        }
    }
}

fn format_key(key: &str, format: KeyFormat) -> String {
    let Some(parsed) = parse_key(key) else {
        return key.to_owned();
    };
    match format {
        KeyFormat::OpenKey => parsed.open.to_owned(),
        KeyFormat::Musical => parsed.musical.to_owned(),
        KeyFormat::CamelotPadded if parsed.camelot.len() == 2 => format!("0{}", parsed.camelot),
        KeyFormat::Camelot | KeyFormat::CamelotPadded => parsed.camelot.to_owned(),
    }
}

fn convert_track(
    track: &mut SnapTrack,
    theirs: Option<&SnapTrack>,
    caps: Caps,
    opts: &SyncOptions,
    tally: &mut Tally,
) -> u32 {
    if let Some(key) = track.key.take() {
        track.key = Some(format_key(&key, opts.key_format));
    }
    let fitted = fit_cues(&track.cues, caps, opts.overflow, tally);
    let (cues, written) = apply_policy(fitted, theirs, opts.cue_policy);
    track.cues = cues;
    if !caps.multi_grid {
        track.grid.truncate(1);
    }
    if let Some(existing) = theirs.filter(|t| opts.protect_grids && !t.grid.is_empty()) {
        track.grid.clone_from(&existing.grid);
    }
    written
}

fn exclude(nodes: Vec<SnapNode>, prefix: &str) -> Vec<SnapNode> {
    nodes
        .into_iter()
        .filter_map(|node| match node {
            SnapNode::Folder { name, children } if !name.starts_with(prefix) => {
                Some(SnapNode::Folder {
                    name,
                    children: exclude(children, prefix),
                })
            }
            SnapNode::Playlist { name, entries } if !name.starts_with(prefix) => {
                Some(SnapNode::Playlist { name, entries })
            }
            _ => None,
        })
        .collect()
}

fn prune(nodes: &mut [SnapNode], gone: &HashSet<String>) {
    for node in nodes {
        match node {
            SnapNode::Folder { children, .. } => prune(children, gone),
            SnapNode::Playlist { entries, .. } => entries.retain(|e| !gone.contains(e)),
        }
    }
}

/// Removes tracks that have no local path, and their playlist entries. Returns how many.
fn drop_pathless(snap: &mut Snapshot) -> usize {
    let gone: HashSet<String> = snap
        .tracks
        .iter()
        .filter(|t| t.path.is_none())
        .map(|t| t.external_id.clone())
        .collect();
    if gone.is_empty() {
        return 0;
    }
    snap.tracks.retain(|t| t.path.is_some());
    prune(&mut snap.playlists, &gone);
    gone.len()
}

/// More than one tempo among a track's grid markers (a fluid grid that isn't a single BPM).
fn has_tempo_changes(grid: &[cf_core::snapshot::GridMarker]) -> bool {
    grid.windows(2).any(|w| (w[0].bpm - w[1].bpm).abs() > 0.005)
}

fn lost_fields(app: DjApp) -> Vec<String> {
    let names: &[&str] = match app {
        DjApp::Rekordbox => &["albumArtist"],
        // NML cues carry no color (hot cue colors are fixed by type in Traktor).
        DjApp::Traktor => &["albumArtist", "cueColors"],
        DjApp::AppleMusic => &["cues", "grid"],
        _ => &[],
    };
    names.iter().map(|n| (*n).to_owned()).collect()
}

/// Diff of the converted snapshot against the target as read (everything is an add without it).
fn diff(
    out: &Snapshot,
    theirs: Option<&Snapshot>,
    linked: &HashSet<String>,
    mirror: bool,
    summary: &mut PlanSummary,
) {
    let their_tracks = tracks_by_key(theirs);
    let their_keys_by_id = theirs.map(keys_by_id).unwrap_or_default();
    // Our match key per track id: the target's key for linked tracks (SAFE-12), else ours.
    let mut our_ids = keys_by_id(out);
    for id in linked {
        if let Some(k) = their_keys_by_id.get(id.as_str()) {
            our_ids.insert(id.as_str(), k.clone());
        }
    }
    let mut ours_keys = HashSet::new();
    for track in &out.tracks {
        let Some(key) = our_ids.get(track.external_id.as_str()).cloned() else {
            continue;
        };
        match their_tracks.get(&key) {
            None => summary.tracks_added += 1,
            Some(existing) => {
                let mut same = (*existing).clone();
                same.external_id.clone_from(&track.external_id);
                if same != *track {
                    summary.tracks_updated += 1;
                }
            }
        }
        ours_keys.insert(key);
    }
    let their_lists = theirs.map(flat).unwrap_or_default();
    let our_lists = flat_with(out, &our_ids);
    for (path, (folder, keys)) in &our_lists {
        match their_lists.get(path) {
            None => summary.playlists_added += 1,
            Some((_, existing)) if !folder && existing != keys => summary.playlists_updated += 1,
            Some(_) => {}
        }
    }
    if mirror {
        summary.tracks_removed = count(
            their_tracks
                .keys()
                .filter(|k| !ours_keys.contains(*k))
                .count(),
        );
        summary.playlists_removed = count(
            their_lists
                .keys()
                .filter(|p| !our_lists.contains_key(*p))
                .count(),
        );
    }
}

/// SAFE-12: a track we synced before keeps the target's identity even when its file moved. Each
/// track whose `link_id` names a track the target still has takes that id (playlist entries
/// follow), so adapters update the app's entry instead of adding a new one. Returns the ids
/// that were adopted; at most one of our tracks claims each target id.
fn adopt_links(out: &mut Snapshot, theirs: Option<&Snapshot>) -> HashSet<String> {
    let mut adopted = HashSet::new();
    let Some(theirs) = theirs else {
        return adopted;
    };
    let their_ids: HashSet<&str> = theirs
        .tracks
        .iter()
        .map(|t| t.external_id.as_str())
        .collect();
    // old id -> new id, applied to playlist entries in one pass (no chaining).
    let mut renamed: HashMap<String, String> = HashMap::new();
    let mut adopting = Vec::new();
    for (i, track) in out.tracks.iter_mut().enumerate() {
        let Some(link) = track.link_id.take() else {
            continue;
        };
        if their_ids.contains(link.as_str()) && adopted.insert(link.clone()) {
            adopting.push((i, link));
        }
    }
    let adopting_rows: HashSet<usize> = adopting.iter().map(|(i, _)| *i).collect();
    // One of our unlinked ids equal to an adopted target id would make two tracks share it.
    for (i, track) in out.tracks.iter_mut().enumerate() {
        if !adopting_rows.contains(&i) && adopted.contains(&track.external_id) {
            let new = format!("cf:{}", track.external_id);
            renamed.insert(std::mem::replace(&mut track.external_id, new.clone()), new);
        }
    }
    for (i, link) in adopting {
        if let Some(track) = out.tracks.get_mut(i) {
            let old = std::mem::replace(&mut track.external_id, link.clone());
            if old != link {
                renamed.insert(old, link);
            }
        }
    }
    if !renamed.is_empty() {
        rename_entries(&mut out.playlists, &renamed);
    }
    adopted
}

fn rename_entries(nodes: &mut [SnapNode], renamed: &HashMap<String, String>) {
    for node in nodes {
        match node {
            SnapNode::Folder { children, .. } => rename_entries(children, renamed),
            SnapNode::Playlist { entries, .. } => {
                for e in entries {
                    if let Some(new) = renamed.get(e.as_str()) {
                        e.clone_from(new);
                    }
                }
            }
        }
    }
}

/// Converts our snapshot into what `app` will receive: cue limits/conversion, key notation,
/// grid protection, excluded playlists. `theirs` (the target as read, if any) drives the cue
/// policy and grid protection. Custom tags are put into comment/grouping by the caller
/// ([`tags_text`]) before this runs.
pub fn convert(
    ours: &Snapshot,
    theirs: Option<&Snapshot>,
    app: DjApp,
    opts: &SyncOptions,
) -> (Snapshot, PlanSummary) {
    let caps = caps(app);
    let their_tracks = tracks_by_key(theirs);
    let mut out = ours.clone();
    // Targets with no way to hold a track without a file (LIB-26): leave streaming references
    // out instead of failing the post-write verify (SAFE-02) and rolling the whole export back.
    let streaming_dropped = if matches!(app, DjApp::Traktor | DjApp::Serato) {
        drop_pathless(&mut out)
    } else {
        0
    };
    let linked = adopt_links(&mut out, theirs);
    let their_by_id: HashMap<&str, &SnapTrack> = theirs
        .map(|s| {
            s.tracks
                .iter()
                .map(|t| (t.external_id.as_str(), t))
                .collect()
        })
        .unwrap_or_default();
    let mut tally = Tally::default();
    let mut summary = PlanSummary::default();
    let mut written = 0_u32;
    for track in &mut out.tracks {
        let matched = if linked.contains(&track.external_id) {
            their_by_id.get(track.external_id.as_str()).copied()
        } else {
            track_key(track).and_then(|k| their_tracks.get(&k).copied())
        };
        // Our times into the app's (SYNC-17) before anything of the target's is kept: kept
        // target cues/grids are already in the app's time base.
        crate::offsets::shift_track(track, app, true);
        written = written.saturating_add(convert_track(track, matched, caps, opts, &mut tally));
    }
    if !opts.exclude_prefix.is_empty() {
        out.playlists = exclude(std::mem::take(&mut out.playlists), &opts.exclude_prefix);
    }
    summary.cues_written = written;
    summary.cue_warnings = tally.warnings();
    summary.fields_lost = lost_fields(app);
    if streaming_dropped > 0 {
        summary.fields_lost.push("streamingReferences".to_owned());
    }
    // NML stores one BPM per track plus anchors: tempo changes inside a track collapse (SYNC-19).
    if app == DjApp::Traktor && out.tracks.iter().any(|t| has_tempo_changes(&t.grid)) {
        summary.fields_lost.push("tempoChanges".to_owned());
    }
    diff(&out, theirs, &linked, opts.mirror, &mut summary);
    (out, summary)
}

// ---------------------------------------------------------------------------------------------
// SAFE-07 and SAFE-02
// ---------------------------------------------------------------------------------------------

/// SAFE-07 checks on the converted snapshot: BPM 20..=400 when set, duration > 0 when set,
/// paths present for non-streaming tracks, cue times inside the duration. Reasons are i18n keys
/// `sync.blockers.bpmRange|durationZero|noPath|cueOutside`.
pub fn sanity(snap: &Snapshot) -> Vec<Blocker> {
    let mut out = Vec::new();
    for track in &snap.tracks {
        let mut reasons = Vec::new();
        if track
            .bpm
            .is_some_and(|b| !b.is_finite() || !(20.0..=400.0).contains(&b))
        {
            reasons.push("bpmRange");
        }
        if track
            .duration_ms
            .is_some_and(|d| !d.is_finite() || d <= 0.0)
        {
            reasons.push("durationZero");
        }
        if track.path.is_none() && track.stream_uri.is_none() {
            reasons.push("noPath");
        }
        let limit = track.duration_ms.filter(|d| d.is_finite() && *d > 0.0);
        let outside = track.cues.iter().any(|c| {
            let end = c.end_ms.unwrap_or(c.start_ms);
            !c.start_ms.is_finite() || c.start_ms < 0.0 || limit.is_some_and(|d| end > d + 1.0)
        });
        if outside {
            reasons.push("cueOutside");
        }
        for reason in reasons {
            out.push(Blocker {
                track: track.external_id.clone(),
                reason: format!("sync.blockers.{reason}"),
            });
        }
    }
    out
}

/// SAFE-02: track count, playlist names/membership/order and cue counts per track must match.
/// Mismatches are `key:count` strings
/// (`sync.verify.trackCount|playlistMissing|playlistOrder|cueCount`).
pub fn verify(expected: &Snapshot, actual: &Snapshot) -> VerifyReport {
    let mut mismatches = Vec::new();
    if expected.tracks.len() != actual.tracks.len() {
        let diff = expected.tracks.len().abs_diff(actual.tracks.len());
        mismatches.push(format!("sync.verify.trackCount:{diff}"));
    }
    let got = tracks_by_key(Some(actual));
    let cue_diffs = expected
        .tracks
        .iter()
        .filter_map(|t| track_key(t).map(|k| (k, t.cues.len())))
        .filter(|(key, n)| got.get(key).is_some_and(|m| m.cues.len() != *n))
        .count();
    if cue_diffs > 0 {
        mismatches.push(format!("sync.verify.cueCount:{cue_diffs}"));
    }
    let want_lists = flat(expected);
    let got_lists = flat(actual);
    let mut missing = 0;
    let mut order = 0;
    for (path, (_, keys)) in &want_lists {
        match got_lists.get(path) {
            None => missing += 1,
            Some((_, found)) if found != keys => order += 1,
            Some(_) => {}
        }
    }
    if missing > 0 {
        mismatches.push(format!("sync.verify.playlistMissing:{missing}"));
    }
    if order > 0 {
        mismatches.push(format!("sync.verify.playlistOrder:{order}"));
    }
    VerifyReport {
        ok: mismatches.is_empty(),
        mismatches,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests
mod tests {
    use super::*;
    use cf_core::snapshot::GridMarker;

    fn cue(kind: CueKind, slot: Option<u8>, at: f64) -> SnapCue {
        SnapCue {
            kind,
            slot,
            start_ms: at,
            end_ms: None,
            label: None,
            color: None,
        }
    }

    fn track(path: &str, cues: Vec<SnapCue>) -> SnapTrack {
        SnapTrack {
            external_id: path.into(),
            path: Some(path.into()),
            cues,
            ..SnapTrack::default()
        }
    }

    #[test]
    fn overflow_and_loops() {
        let mut lp = cue(CueKind::Loop, Some(1), 5000.0);
        lp.end_ms = Some(9000.0);
        let mut cues: Vec<SnapCue> = (0..10)
            .map(|i| cue(CueKind::Hot, Some(i), f64::from(i) * 1000.0))
            .collect();
        cues.push(lp);
        let ours = Snapshot {
            tracks: vec![track("/a.mp3", cues)],
            ..Snapshot::default()
        };
        let (out, plan) = convert(&ours, None, DjApp::Rekordbox, &SyncOptions::default());
        let t = &out.tracks[0];
        assert_eq!(t.cues.iter().filter(|c| c.kind == CueKind::Hot).count(), 8);
        assert_eq!(
            t.cues.iter().filter(|c| c.kind == CueKind::Memory).count(),
            2
        );
        assert_eq!(plan.tracks_added, 1);
        assert!(!plan.cue_warnings.is_empty());
        // Apple stores no cues.
        let (apple, _) = convert(&ours, None, DjApp::AppleMusic, &SyncOptions::default());
        assert!(apple.tracks[0].cues.is_empty());
    }

    #[test]
    fn policy_and_grid_protection() {
        let theirs_track = SnapTrack {
            grid: vec![GridMarker {
                pos_ms: 1.0,
                bpm: 120.0,
                beat_in_bar: 1,
            }],
            ..track("/A.mp3", vec![cue(CueKind::Memory, None, 1.0)])
        };
        let theirs = Snapshot {
            tracks: vec![theirs_track],
            ..Snapshot::default()
        };
        let ours = Snapshot {
            tracks: vec![track("/a.mp3", vec![cue(CueKind::Hot, Some(0), 2.0)])],
            ..Snapshot::default()
        };
        let (out, plan) = convert(
            &ours,
            Some(&theirs),
            DjApp::Rekordbox,
            &SyncOptions::default(),
        );
        assert_eq!(out.tracks[0].cues, theirs.tracks[0].cues);
        assert_eq!(out.tracks[0].grid.len(), 1);
        assert_eq!(plan.tracks_added, 0);
        let opts = SyncOptions {
            cue_policy: CuePolicy::MergeSlots,
            ..SyncOptions::default()
        };
        let (out, plan) = convert(&ours, Some(&theirs), DjApp::Rekordbox, &opts);
        assert_eq!(out.tracks[0].cues.len(), 2);
        assert_eq!(plan.cues_written, 1);
    }

    #[test]
    fn sanity_and_verify() {
        let bad = SnapTrack {
            bpm: Some(900.0),
            duration_ms: Some(1000.0),
            cues: vec![cue(CueKind::Hot, Some(0), 5000.0)],
            ..track("/a.mp3", Vec::new())
        };
        let snap = Snapshot {
            tracks: vec![bad],
            ..Snapshot::default()
        };
        let reasons: Vec<String> = sanity(&snap).into_iter().map(|b| b.reason).collect();
        assert_eq!(
            reasons,
            ["sync.blockers.bpmRange", "sync.blockers.cueOutside"]
        );
        let ok = Snapshot::default();
        assert!(verify(&ok, &ok).ok);
        assert!(!verify(&snap, &ok).ok);
    }

    #[test]
    fn keys_and_versions() {
        assert_eq!(format_key("Am", KeyFormat::CamelotPadded), "08A");
        assert_eq!(format_key("Am", KeyFormat::OpenKey), "1m");
        assert_eq!(
            version_support(DjApp::Traktor, Some("20")),
            Support::Supported
        );
        assert_eq!(
            version_support(DjApp::Rekordbox, Some("2.0")),
            Support::Unknown
        );
        assert_eq!(tags_text(&[("Vibe".into(), "Dark".into())]), "#Vibe:Dark");
    }

    #[test]
    fn relocated_track_keeps_target_identity() {
        let mut moved = track("/new/a.mp3", vec![]);
        moved.external_id = "5".into();
        moved.link_id = Some("77".into());
        let mut other = track("/b.mp3", vec![]);
        other.external_id = "77".into(); // our own id, equal to the target's id of `moved`
        let ours = Snapshot {
            tracks: vec![moved, other],
            playlists: vec![SnapNode::Playlist {
                name: "P".into(),
                entries: vec!["5".into(), "77".into()],
            }],
            ..Snapshot::default()
        };
        let mut old = track("/old/a.mp3", vec![cue(CueKind::Hot, Some(0), 1.0)]);
        old.external_id = "77".into();
        let theirs = Snapshot {
            tracks: vec![old],
            ..Snapshot::default()
        };
        let (out, plan) = convert(
            &ours,
            Some(&theirs),
            DjApp::Rekordbox,
            &SyncOptions::default(),
        );
        let ids: Vec<&str> = out.tracks.iter().map(|t| t.external_id.as_str()).collect();
        assert_eq!(ids, ["77", "cf:77"]);
        assert_eq!(
            out.playlists,
            [SnapNode::Playlist {
                name: "P".into(),
                entries: vec!["77".into(), "cf:77".into()],
            }]
        );
        // Matched by link: target cues kept (IfTargetEmpty), one update, one add.
        assert_eq!(out.tracks[0].cues.len(), 1);
        assert_eq!((plan.tracks_added, plan.tracks_updated), (1, 1));
    }
}
