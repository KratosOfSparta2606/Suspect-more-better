//! What the panels say in the player's language where the program's own words are English in the code: the key each has in the languages' files
//! (`locales/`). `panel.…` are these very texts; the others are of something else that says the same.
use std::borrow::Cow;
use std::fmt::Display;

use suspect_core::i18n;

/// English as the code has it; the key of the same text in the languages' files, if there is one; Spanish, if that key does not have it.
type Word = (&'static str, &'static str, &'static str);

/// `text` in the language shown; what is not known here stays as it is.
pub(super) fn say(text: &str) -> Cow<'_, str> {
    let language = i18n::language();
    if language == "en" {
        return Cow::Borrowed(text);
    }
    let Some(&(_, key, spanish)) = WORDS.iter().flat_map(|part| part.iter()).find(|word| word.0 == text) else { return Cow::Borrowed(text) };
    match (language, key) {
        ("es", _) if !spanish.is_empty() => Cow::Borrowed(spanish),
        (_, "") => Cow::Borrowed(text),
        // (Written for here: small where it stands within a line.)
        _ if key.starts_with("panel.") => Cow::Borrowed(i18n::text(key)),
        _ => Cow::Owned(capital(i18n::text(key))),
    }
}

/// [`say`] with values in it, each `{}` one of them in turn.
pub(super) fn with(text: &str, values: &[&dyn Display]) -> String {
    let said = say(text);
    let mut parts = said.split("{}");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for (i, part) in parts.enumerate() {
        out += &values.get(i).map(ToString::to_string).unwrap_or_default();
        out += part;
    }
    out
}

/// What the renderer says of frame generation (`render/generate.rs`, `streamline.rs`), a value where `{}` is, and the same text's key in the
/// languages' files. The first that fits counts.
const STATES: &[(&str, &str)] = &[
    ("{}. Streamline is not used in this start: {}", "look.fg_state.aside"),
    ("{}. DLSS was chosen and makes none here: {}", "look.fg_state.instead"),
    ("No frame generation: {} refuses pictures of this size (the log says how)", "look.fg_state.refuses"),
    ("No frame generation: {}", "look.fg_state.none"),
    ("Frame generation: {}x asked for, {}x shown by Streamline", "look.fg_state.fewer"),
    ("Frame generation: {}x by {}. For more, turn on the MFG unlocker and restart", "look.fg_state.unlock"),
    ("Frame generation: {}x by {}, the most it makes here", "look.fg_state.most"),
    ("Frame generation: {}x by {}. More than 2x counts from the next start on", "look.fg_state.more_next_start"),
    ("Frame generation: {}x by {}. More than 2x failed here, and the log says how", "look.fg_state.more_failed"),
    ("Frame generation: {}x by {}. For more, turn VSync (Sync interval) off, or the MFG unlocker on, and restart", "look.fg_state.more_vsync"),
    ("Frame generation: {}x by {}. More than 2x needs Frame generation pacing on auto or Suspect, from the next start on", "look.fg_state.more_pacing"),
    ("Frame generation: {}x by {}", "look.fg_state.makes"),
    ("Frame generation: {}x, by Streamline", "look.fg_state.streamline"),
    ("{}'s counts from the next start on", "look.fg_state.next_start"),
    ("it needs DLSS or FSR as the upscaler: the game's own does not say what is needed of a frame", "look.fg_state.needs_upscaler"),
    ("it needs an RTX 40 or 50, and nothing is missing here. FSR's frame generation runs on this card", "look.fg_state.needs_card"),
    (
        "Hardware-accelerated GPU scheduling is off in Windows, and Streamline needs it. Turn it on in Windows' Settings > System > Display > Graphics and restart the PC",
        "look.fg_state.gpu_scheduling",
    ),
    (
        "AMD's file {} is missing in {}. Close the game and download AMD's files in Suspect's launcher: Graphics > DLSS and FSR files > AMD FSR",
        "look.fg_state.needs_amd_part",
    ),
    ("Intel's files are missing. Choose Save and restart now in this menu, and SUSPECT NATIVE fetches them", "look.fg_state.needs_intel"),
    ("AMD's library has no frame generation for this card", "look.fg_state.no_amd"),
    ("AMD's files are missing. Close the game and download them in Suspect's launcher: Graphics > DLSS and FSR files > AMD FSR", "look.fg_state.needs_amd"),
];

/// [`say`] of what the renderer says of frame generation: its reasons are said in the language, too.
pub(super) fn state(text: &str) -> String {
    for (name, why) in [("DLSS: ", "; FSR: "), ("FSR: ", ""), ("XeSS: ", ""), ("MVFG: ", ""), ("Streamline: ", "")] {
        let Some(rest) = text.strip_prefix(name) else { continue };
        return match rest.split_once(why).filter(|_| !why.is_empty()) {
            Some((dlss, fsr)) => format!("{name}{}{why}{}", state(dlss), state(fsr)),
            None => format!("{name}{}", state(rest)),
        };
    }
    let Some((values, key)) = STATES.iter().find_map(|&(english, key)| Some((values(text, english)?, key))) else { return say(text).into_owned() };
    let values: Vec<String> = values.into_iter().map(state).collect();
    i18n::format(key, &values.iter().map(|value| value as &dyn Display).collect::<Vec<_>>())
}

/// What `text` has where `english` has `{}`; none: it is another text.
fn values<'a>(text: &'a str, english: &str) -> Option<Vec<&'a str>> {
    let (first, others) = english.split_once("{}").map_or((english, None), |(first, others)| (first, Some(others)));
    let mut rest = text.strip_prefix(first)?;
    let Some(others) = others else { return rest.is_empty().then(Vec::new) };
    let mut parts: Vec<&str> = others.split("{}").collect();
    let last = parts.pop()?;
    let mut found = Vec::new();
    for part in parts {
        let (value, after) = rest.split_once(part)?;
        found.push(value);
        rest = after;
    }
    found.push(rest.strip_suffix(last)?);
    Some(found)
}

/// It with a capital at its beginning, and no other letter changed.
pub(super) fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

const WORDS: [&[Word]; 5] = [FIGURES, LIMITS, MENU, TOOLS, NEURAL];

/// The figures (F3).
const FIGURES: &[Word] = &[
    ("Frame", "perf.frame", ""),
    ("On screen", "panel.on_screen", ""),
    ("Frame gen", "perf.frame_gen", ""),
    ("Rests (other window)", "perf.frame_gen.rests", ""),
    ("1% low", "perf.1pct_low", ""),
    ("0.1% low", "perf.01pct_low", ""),
    ("Longest", "perf.longest", "El más largo"),
    ("Console", "perf.console", ""),
    ("Build", "perf.build", ""),
    ("Scene", "perf.scene", ""),
    ("Output", "perf.output", ""),
    ("Window", "perf.window", ""),
    ("Upscaler", "perf.upscaler", ""),
    ("Title's own", "perf.upscaler.own", ""),
    (", no RR", "panel.no_rr", ""),
    ("waits", "panel.waits", ""),
    ("(restart)", "panel.restart", ""),
    ("(filtered)", "panel.filtered", ""),
    ("On", "perf.on", ""),
    ("Off", "perf.off", ""),
    ("On + boost", "perf.reflex.boost", ""),
    ("Rests (XeSS)", "panel.rests_xess", ""),
    ("Ray tracing", "perf.ray_tracing", ""),
    ("Hardware (DXR)", "perf.ray_tracing.hardware", ""),
    ("Waits for GPU", "perf.gpu_wait", ""),
    ("Reflex waits", "panel.reflex_waits", ""),
    ("Draws", "perf.draws", ""),
    ("Dropped", "perf.dropped", ""),
    ("PCIe lanes", "panel.pcie_lanes", ""),
    ("GPU temp", "perf.gpu_temp", ""),
    ("Game RAM", "perf.game_ram", ""),
    ("PC RAM", "panel.pc_ram", ""),
    ("Commit", "perf.commit", "Memoria reservada"),
    ("RAM cache", "panel.ram_cache", ""),
    ("Off on this card", "look.host_cache.off_here", ""),
    ("Cache saved", "panel.cache_saved", ""),
    ("restores", "panel.restores", ""),
    ("errors", "panel.errors", ""),
    ("Cache kept", "panel.cache_kept", ""),
    ("captured", "panel.captured", ""),
    ("expired", "panel.expired", ""),
    ("late", "panel.late", ""),
    ("Shared", "perf.shared", ""),
    ("Moved out", "panel.moved_out", ""),
    ("CPU game", "perf.game_cpu", ""),
    ("CPU PC", "perf.system_cpu", ""),
    ("Free RAM", "perf.free_ram", ""),
    ("RAM + page file left", "perf.commit_left", "RAM + paginación libre"),
    ("Ready", "perf.ready", ""),
    ("queued", "panel.queued", ""),
    ("Pipelines", "perf.pipelines", ""),
    ("This panel", "perf.panel_cost", ""),
    ("µs a frame", "panel.s_a_frame", ""),
    ("Held up", "panel.held_up", ""),
    ("Held up, all threads", "panel.held_up_all_threads", ""),
    ("Waits for programs", "panel.waits_for_programs", ""),
    ("Waits for textures", "panel.waits_for_textures", ""),
    ("Textures made", "panel.textures_made", ""),
    ("Memory mappings", "perf.phase.tiles_send", ""),
    ("Heaps made", "panel.heaps_made", ""),
    ("Buffers followed", "panel.buffers_followed", ""),
    ("Pages", "panel.pages", ""),
    ("Lists sent", "panel.lists_sent", ""),
    ("Present", "perf.phase.present", ""),
    ("Windows' memory", "panel.windows_memory", ""),
    ("Log lines", "panel.log_lines", ""),
    ("Textures' books", "panel.textures_books", ""),
    ("Files' textures", "panel.files_textures", ""),
    ("Kept for later", "panel.kept_for_later", ""),
    ("Drawn textures", "panel.drawn_textures", ""),
    ("Buffers", "panel.buffers", ""),
    ("Heaps' free space", "perf.heaps_free", ""),
    ("Named by no pool", "perf.unnamed_vram", "Sin clasificar"),
    ("threads", "panel.threads", ""),
    ("sticks", "panel.sticks", ""),
    ("waiting", "panel.waiting", ""),
];

/// What limits the frames (F2).
const LIMITS: &[Word] = &[
    ("What limits the frames", "panel.what_limits_the_frames", ""),
    ("Not known yet", "panel.not_known_yet", ""),
    ("Windows has only {} GB of memory left to give", "panel.windows_has_only_gb_of_memory_left_to_give", ""),
    ("Close other programs, or make room for the page file", "panel.close_other_programs_or_make_room_for_the", ""),
    ("Pipelines are being made ({})", "panel.pipelines_are_being_made", ""),
    ("It passes by itself", "panel.it_passes_by_itself", ""),
    ("The screen's rate: {} real frames a second", "panel.the_screen_s_rate_real_frames_a_second", ""),
    (
        "A lower frame generation, or \"Stay under the screen's rate\" off",
        "panel.a_lower_frame_generation_or_stay_under_the",
        "",
    ),
    ("VSync: this screen of {} Hz leaves {} real frames a second at {}x", "panel.vsync_this_screen_of_hz_leaves_real_frames", ""),
    (
        "\"Sync interval\" on Default (Game) and \"Allow tearing\" on (from the next start), or a lower frame generation",
        "panel.sync_interval_on_default_game_and_allow",
        "",
    ),
    ("The limit of {} frames a second", "panel.the_limit_of_frames_a_second", ""),
    ("Set a higher limit", "panel.set_a_higher_limit", ""),
    ("The graphics card, busy {}%", "panel.the_graphics_card_busy", ""),
    ("A lower render size or upscaler mode, or less ray tracing", "panel.a_lower_render_size_or_upscaler_mode_or", ""),
    (
        "The graphics card, busy {}%: Reflex holds each frame back {} ms for it",
        "panel.the_graphics_card_busy_reflex_holds_each",
        "",
    ),
    ("The graphics card and the processor: the card is busy {}%", "panel.the_graphics_card_and_the_processor_the", ""),
    ("A lower render size helps a little, frame generation more", "panel.a_lower_render_size_helps_a_little_frame", ""),
    ("The processor: the card is busy only {}%", "panel.the_processor_the_card_is_busy_only", ""),
    (
        "Frame generation, or fewer programs beside the game; a lower render size will not help",
        "panel.the_processor_the_card_is_busy_only.about",
        "",
    ),
    ("The card's memory is nearly full ({} of {} GB)", "panel.the_card_s_memory_is_nearly_full_of_gb", ""),
    (
        "Lower textures, a higher memory limit, or close what else uses the card",
        "panel.lower_textures_a_higher_memory_limit_or",
        "",
    ),
    ("The memory runs at {} MT/s and is made for {}", "panel.the_memory_runs_at_mt_s_and_is_made_for", ""),
    ("Turn on XMP or EXPO in the BIOS", "panel.turn_on_xmp_or_expo_in_the_bios", ""),
];

/// The menu (F1).
const MENU: &[Word] = &[
    // (The settings' own words for their choices.)
    ("centered", "panel.centered", ""),
    ("screen edges", "panel.screen_edges", ""),
    ("borderless", "panel.borderless", ""),
    ("windowed", "panel.windowed", ""),
    ("custom", "panel.custom", ""),
    ("varied", "panel.varied", ""),
    ("rain", "panel.rain", ""),
    ("no cap", "panel.no_cap", ""),
    ("Upscaling quality", "panel.upscaling_quality", ""),
    ("Automatic", "panel.automatic", ""),
    ("Off (Default)", "panel.off_default", ""),
    ("On (Default)", "panel.on_default", ""),
    ("Game Default", "panel.game_default", ""),
    ("Select DLSS and use the DLSS 5 tab for optional neural rendering.", "panel.game_default.about", ""),
    ("Changed", "panel.changed", ""),
    ("High cost", "panel.high_cost", ""),
    ("Medium cost", "panel.medium_cost", ""),
    ("Low cost", "panel.low_cost", ""),
    ("Auto Optimize", "look.simple.optimize", ""),
    (
        "Choose a graphics goal or test which quality setting can hold 30 FPS.",
        "panel.low_cost.about",
        "",
    ),
    ("Zip logs", "panel.zip_logs", ""),
    ("More actions", "panel.more_actions", ""),
    ("Open the settings advisor, profiles, history and other tools.", "panel.more_actions.about", ""),
    ("Close", "look.close.label", ""),
    ("Return to the game.", "panel.return_to_the_game", ""),
    ("Expert", "panel.expert", ""),
    ("Expert mode", "look.simple.expert", ""),
    ("Show every setting, or only the main ones. Search always finds every setting.", "panel.expert.about", ""),
    ("Save options", "panel.save_options", ""),
    ("Save and restart the game, or save and close it.", "panel.save_and_restart_the_game_or_save_and_close", ""),
    ("Profile", "look.bar.profile", ""),
    (
        "Switch to another player profile, or add one. Each profile has its own saves and settings.",
        "panel.switch_to_another_player_profile_or_add_one",
        "",
    ),
    ("Save changes", "panel.save_changes", ""),
    ("Save current settings. Some changes require a restart.", "panel.save_current_settings_some_changes_require", ""),
    ("Tools", "look.tab.tools", ""),
    ("Select", "look.foot.select", ""),
    ("Back", "look.foot.back", ""),
    ("Space", "panel.space", ""),
    ("Enter", "panel.enter", ""),
    ("Triangle", "panel.triangle", ""),
    ("Square", "panel.square", ""),
    ("Cross", "panel.cross", ""),
    ("Circle", "panel.circle", ""),
    ("View", "panel.view", ""),
    ("High VRAM", "panel.high_vram", ""),
    ("Frame ms", "panel.frame_ms", ""),
    ("Hold V for fullscreen", "panel.hold_v_for_fullscreen", ""),
    ("Hold L3 for fullscreen", "panel.hold_l3_for_fullscreen", ""),
    ("Live scene", "panel.live_scene", ""),
    (
        "Menu in the middle. Ctrl + arrows (pad: View + d-pad) move it.",
        "panel.live_scene.about",
        "",
    ),
    (
        "Menu moved ({}% across, {}% down). Ctrl + Home puts it back in the middle.",
        "panel.menu_moved_across_down_ctrl_home_puts_it",
        "",
    ),
    ("Rebind cancelled.", "panel.rebind_cancelled", ""),
    ("Cleared {} (saved to {}).", "panel.cleared_saved_to", ""),
    ("Cleared {} (save failed: {}).", "panel.cleared_save_failed", ""),
    ("Bound {} -> {} (saved to {}).", "panel.bound_saved_to", ""),
    ("Bound {} live, but could not save controls.ini ({}).", "panel.bound_live_but_could_not_save_controls_ini", ""),
    (" Also on: {}.", "panel.also_on", ""),
];

/// The menu's tools page.
const TOOLS: &[Word] = &[
    ("Best quality at stable 30 FPS", "panel.best_quality_at_stable_30_fps", ""),
    ("Maximum FPS", "panel.maximum_fps", ""),
    ("Balanced", "panel.balanced", ""),
    ("Maximum quality", "panel.maximum_quality", ""),
    ("Native quality", "panel.native_quality", ""),
    ("Low latency", "panel.low_latency", ""),
    ("Best quality at stable 60 FPS", "panel.best_quality_at_stable_60_fps", ""),
    ("Change undone", "panel.change_undone", ""),
    ("Change restored", "panel.change_restored", ""),
    ("No further changes in this session", "panel.no_further_changes_in_this_session", ""),
    ("Quick tools", "panel.quick_tools", ""),
    ("Settings advisor", "panel.settings_advisor", ""),
    ("Profiles", "panel.profiles", ""),
    ("Changed settings", "panel.changed_settings", ""),
    ("About", "panel.about", ""),
    ("GPU unknown", "panel.gpu_unknown", ""),
    ("Choose a goal", "panel.choose_a_goal", ""),
    ("Undo", "panel.undo", ""),
    ("Redo", "panel.redo", ""),
    ("Pin or unpin selected setting", "panel.pin_or_unpin_selected_setting", ""),
    ("Revert selected setting", "panel.revert_selected_setting", ""),
    ("Opening value", "panel.opening_value", ""),
    ("Reset selected section", "panel.reset_selected_section", ""),
    ("Defaults", "panel.defaults", ""),
    ("Review", "panel.review", ""),
    ("Settings profiles", "panel.settings_profiles", ""),
    ("Manage", "panel.manage", ""),
    ("Menu scale", "panel.menu_scale", ""),
    ("Original toolbar", "panel.original_toolbar", ""),
    ("Return to settings", "panel.return_to_settings", ""),
    ("Run benchmark", "panel.run_benchmark", ""),
    ("Apply now", "panel.apply_now", ""),
    ("Active slot", "panel.active_slot", ""),
    ("Save current settings", "panel.save_current_settings", ""),
    ("Save", "panel.save", ""),
    ("Load this slot", "panel.load_this_slot", ""),
    ("Load", "panel.load", ""),
    ("Rename this slot", "panel.rename_this_slot", ""),
    ("Type name", "panel.type_name", ""),
    ("Duplicate to next slot", "panel.duplicate_to_next_slot", ""),
    ("Restore session backup", "panel.restore_session_backup", ""),
    ("Restore pre-test settings", "panel.restore_pre_test_settings", ""),
    ("Restore", "panel.restore", ""),
    ("Import settings", "panel.import_settings", ""),
    ("Choose file", "panel.choose_file", ""),
    ("Export settings", "panel.export_settings", ""),
    ("Save file", "panel.save_file", ""),
    ("Restore earlier session", "panel.restore_earlier_session", ""),
    ("Revert", "panel.revert", ""),
    ("No changes since first opening F1", "panel.no_changes_since_first_opening_f1", ""),
    ("Profile name", "panel.profile_name", ""),
    ("Select a graphics setting first", "panel.select_a_graphics_setting_first", ""),
    ("Quick Settings favorites updated", "panel.quick_settings_favorites_updated", ""),
    ("Select again to confirm, or Back to cancel", "panel.select_again_to_confirm_or_back_to_cancel", ""),
    ("No saved settings here yet", "panel.no_saved_settings_here_yet", ""),
    ("Settings saved", "panel.settings_saved", ""),
    ("Restored opening value", "panel.restored_opening_value", ""),
    ("Section reset. Ctrl + Z to undo.", "panel.section_reset_ctrl_z_to_undo", ""),
    ("{} applied • Check restart indicators • Ctrl + Z to undo", "panel.applied_check_restart_indicators_ctrl_z_to", ""),
    (
        "Caps at 30 real FPS and disables frame generation; the best tier that holds 30 wins.",
        "panel.caps_at_30_real_fps_and_disables_frame",
        "",
    ),
    (
        "Lower internal resolution and texture detail for throughput. Removes the FPS limit.",
        "panel.lower_internal_resolution_and_texture",
        "",
    ),
    (
        "Suggested from graphics memory and output size. Restores default texture detail.",
        "panel.suggested_from_graphics_memory_and_output",
        "",
    ),
    (
        "Native render scale and default texture detail. Disables generated frames.",
        "panel.native_render_scale_and_default_texture",
        "",
    ),
    (
        "Keep your output resolution. Disable upscaling, neural rendering and generated frames.",
        "panel.keep_your_output_resolution_disable",
        "",
    ),
    (
        "Remove the cap and disable generated frames. Reflex requires compatible hardware.",
        "panel.remove_the_cap_and_disable_generated_frames",
        "",
    ),
    (
        "Caps at 60 real FPS and disables frame generation; the best tier that holds 60 (never a frame under 30) wins.",
        "panel.caps_at_60_real_fps_and_disables_frame",
        "",
    ),
    (
        "Apply now: sets this goal's settings without testing. Ctrl + Z undoes.",
        "panel.apply_now_sets_this_goal_s_settings_without",
        "",
    ),
    (
        "Six settings slots, separate from player saves. Loading imports shareable graphics and controls. Duplicate writes to the next slot. Existing slots require confirmation.",
        "panel.six_settings_slots_separate_from_player",
        "",
    ),
    (
        "Opening values are shown. Select one to restore it without changing other settings.",
        "panel.opening_values_are_shown_select_one_to",
        "",
    ),
    ("Type letters, spaces or numbers. Enter saves. Esc cancels.", "panel.type_letters_spaces_or_numbers_enter_saves", ""),
    ("Use F1 to return to the game. F3 displays performance statistics.", "panel.use_f1_to_return_to_the_game_f3_displays", ""),
    (
        "Hold L3 (left stick click) for fullscreen preview. Hold R3 (right stick click) to compare live graphics with the last edit. Undo and Redo are rows in this list. View goes back from these tools.",
        "panel.hold_l3_left_stick_click_for_fullscreen",
        "",
    ),
    (
        "Hold V for fullscreen preview. Hold B to compare live graphics with the last edit. Ctrl + Z / Y undoes or redoes graphics changes. T opens these tools.",
        "panel.hold_v_for_fullscreen_preview_hold_b_to",
        "",
    ),
];

/// The neural pass (DLSS 5).
const NEURAL: &[Word] = &[
    ("Frame generation is off", "panel.frame_generation_is_off", ""),
    ("DLSS 5 is off", "panel.dlss_5_is_off", ""),
    ("Neural rendering", "panel.neural_rendering", ""),
    // (What the renderer says of itself, where it says the same words each time.)
    ("DLSS 5: no frame yet", "panel.dlss_5_no_frame_yet", ""),
    ("Frame generation rests while a cutscene plays", "panel.frame_generation_rests_while_a_cutscene", ""),
    ("Frame generation (Streamline) rests while another window is in front", "look.fg_state.behind", ""),
    ("Frame generation (Streamline) begins when the world has settled", "panel.frame_generation_streamline_begins_when_the", ""),
    ("Frame generation (Streamline) waits for a frame of the world", "panel.frame_generation_streamline_waits_for_a", ""),
    (
        "Auto takes Streamline on an RTX 40 or 50 if its files are complete and signed and frame generation and the upscaler are on at the start; else SUSPECT NATIVE's own.",
        "panel.auto_takes_streamline_on_an_rtx_40_or_50_if",
        "",
    ),
    (
        "On: the mod for the RTX 20 and 30 is loaded. DLSS's upscaler may refuse to start beside it.",
        "panel.on_the_mod_for_the_rtx_20_and_30_is_loaded",
        "",
    ),
    ("Not needed on this card: it makes several pictures to a frame by itself.", "panel.not_needed_on_this_card_it_makes_several", ""),
    (
        "Automatic: off, because a mod of another maker is loaded that may be an unlocker itself (MFGUnlocker or winmm.dll).",
        "look.mfg_state.other",
        "",
    ),
    (
        "Automatic: off, because the nvngx_dlssg.dll here is too old or unknown to it, so 2x is the most. A newer one, or on, tries it again.",
        "look.mfg_state.old",
        "",
    ),
    (
        "Automatic: off while VSync (Sync interval) is on, because 3x and more do not wait for the screen's refresh. For 3x and more turn VSync off, or this on, and restart.",
        "look.mfg_state.vsync",
        "",
    ),
    (
        "Automatic: it turns on by itself when 3x or more is chosen at the start of the game. 2x does not need it.",
        "look.mfg_state.auto",
        "",
    ),
    ("Off now. It counts from the next start on.", "panel.off_now_it_counts_from_the_next_start_on", ""),
    (
        "Does nothing yet: on an RTX 20 or 30 it needs that mod's own file (winmm.dll or MFGUnlocker.dll in a folder mfg), Streamline's files, and frame generation on at the start.",
        "panel.does_nothing_yet_on_an_rtx_20_or_30_it",
        "",
    ),
    ("Does nothing on this card: it is for the RTX 40.", "panel.does_nothing_on_this_card_it_is_for_the_rtx", ""),
    ("On: this card may make more than one picture to a frame.", "panel.on_this_card_may_make_more_than_one_picture", ""),
    (
        "On, but the nvngx_dlssg.dll in use is too old or unknown to it, so 2x is the most. `suspect-native.exe get-dlss` fetches a newer one.",
        "panel.on_but_the_nvngx_dlssg_dll_in_use_is_too",
        "",
    ),
    (
        "On, but more than 2x failed again and again in this start. The log says how.",
        "look.mfg_state.failed",
        "",
    ),
    ("On. It acts when frame generation begins.", "panel.on_it_acts_when_frame_generation_begins", ""),
    ("Enable DLSS 5", "panel.enable_dlss_5", ""),
    (
        "Turns on NVIDIA's DLSS 5 neural rendering. After the frame has been upscaled, an AI model works on the finished picture and adjusts its tone and fine detail; the rows below set how much. It costs extra GPU time, so expect fewer frames per second. It needs DLSS as the upscaler, or FSR or DittoSR with frame generation on. If NVIDIA's library refuses (card, driver or model too old), the picture stays as it is without it and the status line says why. Experimental. Default: Off.",
        "panel.enable_dlss_5.about",
        "",
    ),
    ("NR Resolution", "panel.nr_resolution", ""),
    (
        "The size DLSS 5 works at, as a part of your output resolution. Below 100% its model sees a smaller picture, so it needs less of the card's time and you get more frames per second back, most of all at 4K. Your picture keeps its full resolution; only what DLSS 5 changes in it is coarser, so fine detail in faces, hair and fabric gains less. Changing it reloads the model, so expect a short hitch. Default: 100%.",
        "panel.nr_resolution.about",
        "",
    ),
    ("NR Keep Lights", "panel.nr_keep_lights", ""),
    (
        "DLSS 5 can turn bright lamps, signs and HDR highlights dimmer and greyer. On: what is bright keeps at least 95% of its own brightness and its color; the rest of the picture stays as DLSS 5 made it. Off: DLSS 5's result is shown as it is. Default: Off.",
        "panel.nr_keep_lights.about",
        "",
    ),
    // Why the upscaler chosen does not work (`render/upscaler.rs`).
    (
        "DLSS is not in use: its file is missing (`suspect-native.exe get-dlss` fetches it). The game's own upscaler works instead.",
        "panel.dlss_is_not_in_use_its_file_is_missing",
        "",
    ),
    (
        "DLSS is not in use: it does not start on this card. The game's own upscaler works instead. FSR works here.",
        "panel.dlss_is_not_in_use_it_does_not_start_on",
        "",
    ),
    (
        "DLSS is not in use: it does not start on this card. The game's own upscaler works instead.",
        "panel.dlss_is_not_in_use_it_does_not_start_on.2",
        "",
    ),
    (
        "FSR is not in use: its library was not loaded. The game's own upscaler works instead.",
        "panel.fsr_is_not_in_use_its_library_was_not",
        "",
    ),
    (
        "The game's own upscaler is working: AMD's FSR files are not here. Get them in Suspect's launcher: Graphics > DLSS and FSR files > AMD FSR.",
        "panel.the_game_s_own_upscaler_is_working_amd_s",
        "",
    ),
    ("NR Passes", "panel.nr_passes", ""),
    (
        "How many times DLSS 5 goes over each picture, 1 to 10. Every pass works on the result of the one before, so the effect gets stronger; the settings below count for each pass. Each pass costs about as much of the card's time and memory as the first, so frames per second drop with every step. More than 2 can look overdone: lower NR Intensity then. If the card has no room for all of them, the ones that fit are used. Changing it reloads the model, so expect a short hitch. Default: 1.",
        "panel.nr_passes.about",
        "",
    ),
    ("NR Preset", "panel.nr_preset", ""),
    (
        "Which of NVIDIA's four neural models (0 to 3) does the work. SUSPECT NATIVE passes the number straight through and has no names for them, so try each in the same spot and keep the one you like. Changing it reloads the model, so expect a short hitch. If the picture looks wrong, go back to 0. Default: 0.",
        "panel.nr_preset.about",
        "",
    ),
    ("NR Style", "panel.nr_style", ""),
    (
        "The look variant (0 to 3) NVIDIA's model applies. Preset picks the model, Style picks how its result looks, and Intensity decides how much of it you get. SUSPECT NATIVE has no names for the four; compare them standing still in a bright scene and keep the one you like. Default: 1.",
        "panel.nr_style.about",
        "",
    ),
    ("NR Intensity", "panel.nr_intensity", ""),
    (
        "How strongly the neural result is blended into the picture, 0% to 100%. 100% is the full effect. Lower it if the picture looks over-processed or too different from normal DLSS. At 0% nothing visible changes but the pass still costs performance; to get rid of it, turn Enable DLSS 5 off. Default: 100%.",
        "panel.nr_intensity.about",
        "",
    ),
    ("NR Local Tone", "panel.nr_local_tone", ""),
    (
        "How much the model may lighten or darken parts of the picture area by area to balance contrast, for example a face in shadow next to a bright window. Higher gives more even, punchier lighting; lower keeps the game's own lighting. At 0% no local tone changes are made. Default: 100%.",
        "panel.nr_local_tone.about",
        "",
    ),
    ("NR Color Tone", "panel.nr_color_tone", ""),
    (
        "How much of DLSS 5's own change to the colors you get. 100% is the model's full color look. Lower it if skin, sky or lights turn too warm, too cold or too strong in color. At 0% the game's own colors stay and DLSS 5 only changes light and fine detail. It does not make DLSS 5 cheaper. Below 100% the picture takes one more small step on the card, and going to or from 100% reloads the model, so expect a short hitch. Default: 100%.",
        "panel.nr_color_tone.about",
        "",
    ),
    ("NR Local Structure", "panel.nr_local_structure", ""),
    (
        "How much the model may restore and sharpen fine detail such as textures, edges, hair and fabric. Higher is crisper; too high can look crunchy or over-sharpened. Lower is softer and closer to plain DLSS. At 0% no detail changes are made. Skin has its own row below. Default: 100%.",
        "panel.nr_local_structure.about",
        "",
    ),
    ("NR Skin Structure", "panel.nr_skin_structure", ""),
    (
        "The same detail control as Local Structure, but only for skin. Auto lets NVIDIA's model choose its own value, which suits most people. Pick a percentage if skin looks too smooth and waxy (raise it) or too grainy and overdone (lower it). Default: Auto.",
        "panel.nr_skin_structure.about",
        "",
    ),
    ("NR Automatic Mask", "panel.nr_automatic_mask", ""),
    (
        "Asks the model to work out for itself where its effect belongs in the picture, instead of treating every pixel the same. Try it if parts of the picture look processed that should not be. If you see odd patches or edges that flicker, turn it off. Default: Off.",
        "panel.nr_automatic_mask.about",
        "",
    ),
    ("NR UI Correction", "panel.nr_ui_correction", ""),
    (
        "Tells the model the picture contains interface (HUD, menus, subtitles) so it tries to keep that from being altered. Turn it on if text or icons look warped, smeared or shimmering with DLSS 5 on. Default: Off.",
        "panel.nr_ui_correction.about",
        "",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_is_there_once_and_whole() {
        let all: Vec<&Word> = WORDS.iter().flat_map(|part| part.iter()).collect();
        for (i, &&(english, key, spanish)) in all.iter().enumerate() {
            assert!(!all[..i].iter().any(|word| word.0 == english), "{english}: twice");
            assert!(key.is_empty() || i18n::lookup(key).is_some(), "{english}: no text {key}");
            assert!(!(key.is_empty() && spanish.is_empty()), "{english}: neither a key nor Spanish");
            assert!(spanish.is_empty() || spanish.matches("{}").count() == english.matches("{}").count(), "{english}: another number of values");
        }
    }

    #[test]
    fn a_state_of_frame_generation_is_said_whole_in_the_language() {
        for &(english, key) in STATES {
            let text = i18n::in_english(|| i18n::text(key).to_owned());
            assert_eq!(text.replace("{0}", "{}").replace("{1}", "{}"), english, "{key}: another text than the renderer's");
        }
        assert_eq!(values("Frame generation: 2x by Streamline. More than 2x counts from the next start on", STATES[7].0), Some(vec!["2", "Streamline"]));
        let why = "No frame generation: DLSS: it needs an RTX 40 or 50, and nothing is missing here. FSR's frame generation runs on this card; FSR: \
                   AMD's files are missing. Close the game and download them in Suspect's launcher: Graphics > DLSS and FSR files > AMD FSR";
        let part = r"Frame generation: 2x by FSR. DLSS was chosen and makes none here: it needs an RTX 40 or 50, and nothing is missing here. FSR's frame generation runs on this card";
        i18n::in_english(|| assert_eq!([state(why), state(part)], [why, part]));
        assert_eq!(values("Frame generation: 4x asked for, 2x shown by Streamline", STATES[4].0), Some(vec!["4", "2"]));
        assert_eq!(values("Frame generation is off", STATES[3].0), None);
        assert_eq!(values("Frame generation: 2x by FSR, or so", STATES[6].0), None);
    }

    #[test]
    fn values_stand_where_the_text_has_them() {
        i18n::in_english(|| {
            assert_eq!(with("Cleared {} (saved to {}).", &[&"Jump", &"a.ini"]), "Cleared Jump (saved to a.ini).");
            assert_eq!([say("Frame"), say("nothing of ours")], ["Frame", "nothing of ours"]);
        });
        assert_eq!([capital("más largo"), capital("DLSS"), capital("")], ["Más largo", "DLSS", ""]);
    }
}
