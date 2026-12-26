//! The game actions that a button on the Edge screen may press.
//!
//! The game has its own list (`ListTriggerableActions`) and only accepts what is on it. An action must be on both lists.
//! This one leaves out what can lose a ship or its cargo with one wrong touch: self destruct, eject, emergency exit and
//! jettison. It also leaves out push to talk, which needs a key that is held down, and the VR and head tracking switches.

/// Never pressed, not even by mistake in the list below. A test checks it.
#[cfg(test)]
const NEVER: &[&str] = &["v_self_destruct", "v_eject", "v_emergency_exit", "v_jettison_volatile_cargo"];

/// The names are CIG's.
const ALLOWED: &[&str] = &[
    // Flight
    "v_flightready",
    "v_toggle_landing_system",
    "v_vtol_toggle",
    "v_transform_cycle",
    "v_lights",
    "v_light_amplification_toggle",
    "v_master_mode_cycle",
    "v_master_mode_set_nav",
    "v_master_mode_set_scm",
    "v_ifcs_vector_decoupling_toggle",
    "v_ifcs_toggle_gforce_safety",
    "v_ifcs_speed_limiter_toggle",
    "v_ifcs_speed_limiter_up",
    "v_ifcs_speed_limiter_down",
    "v_ifcs_throttle_swap_mode",
    "v_ifcs_gravity_compensation_toggle",
    "v_ifcs_wind_compensation_toggle",
    "v_ifcs_proximity_assist_toggle",
    "v_ifcs_stability_toggle",
    "v_ifcs_command_toggle",
    "v_ifcs_core_toggle",
    "v_ifcs_toggle_esp",
    "v_ifcs_reset_gmeter_max",
    "v_flight_advanced_hud_toggle",
    // Travel and landing
    "v_toggle_qdrive_engagement",
    "v_starmap",
    "v_atc_request",
    "v_atc_loading_area_request",
    "v_toggle_docking_request",
    "v_target_hail",
    // Seat modes
    "v_set_flight_mode",
    "v_set_guns_mode",
    "v_set_scan_mode",
    "v_set_quantum_mode",
    "v_set_mining_mode",
    "v_set_salvage_mode",
    "v_set_refuel_mode",
    "v_operator_mode_cycle_back",
    "v_operator_mode_cycle_forward",
    "v_enter_remote_turret_1",
    "v_enter_remote_turret_2",
    "v_enter_remote_turret_3",
    // Power
    "v_power_toggle",
    "v_power_toggle_shields",
    "v_power_toggle_weapons",
    "v_power_toggle_thrusters",
    // Doors
    "v_toggle_all_doors",
    "v_open_all_doors",
    "v_close_all_doors",
    "v_toggle_all_doorlocks",
    "v_lock_all_doors",
    "v_unlock_all_doors",
    "v_toggle_all_portlocks",
    "v_lock_all_ports",
    "v_unlock_all_ports",
    // Weapons
    "v_weapon_gimbals_state_toggle",
    "v_weapon_staggered_fire_toggle",
    "v_weapon_pip_toggle_lead_lag",
    "v_weapon_pip_combination_type_toggle",
    "v_weapon_pip_prec_line_toggle",
    "v_weapon_pip_fade_toggle",
    "v_weapon_ui_scale_toggle",
    // Radar and scanning
    "v_invoke_ping",
    "v_scanning_trigger_scan",
    "v_inc_scan_focus_level",
    "v_dec_scan_focus_level",
    // Mining
    "v_toggle_mining_laser_type",
    "v_mining_use_consumable1",
    "v_mining_use_consumable2",
    "v_mining_use_consumable3",
    "v_mining_use_permanent_modifier",
    // Salvage and tractor beam
    "v_salvage_toggle_gimbal_mode",
    "v_salvage_reset_gimbal",
    "v_salvage_increase_beam_spacing",
    "v_salvage_decrease_beam_spacing",
    "v_salvage_toggle_beam_spacing_axis",
    "v_salvage_focus_all_heads",
    "v_salvage_focus_left",
    "v_salvage_focus_right",
    "v_salvage_focus_fracture",
    "v_salvage_focus_disintegrate",
    "v_salvage_cycle_modifiers_focused",
    "v_salvage_cycle_modifiers_left",
    "v_salvage_cycle_modifiers_right",
    "v_salvage_cycle_modifiers_structural",
    "tractor_beam_vehicle_increase_distance",
    "tractor_beam_vehicle_decrease_distance",
    // The player
    "mobiglas",
    "toggleEquipHelmet",
    "toggle_flashlight",
    "visor_wipe",
    "pc_pit_inventory",
];

/// Emotes can't hurt a ship, so all of them are allowed.
const EMOTES: &str = "emote_";
/// Longest name that is looked at.
const MAX_NAME: usize = 80;

pub fn allowed(name: &str) -> bool {
    name.len() <= MAX_NAME && (ALLOWED.contains(&name) || name.starts_with(EMOTES))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dangerous_actions_are_never_allowed() {
        for name in NEVER {
            assert!(!allowed(name), "{name}");
        }
        for name in ["", "foip_pushtotalk", "hmd_toggle", "V_LIGHTS", "v_lights ", "quit"] {
            assert!(!allowed(name), "{name}");
        }
        assert!(allowed("v_lights"));
        assert!(allowed("emote_wave"));
    }

    #[test]
    fn no_name_is_listed_twice() {
        let mut names = ALLOWED.to_vec();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), ALLOWED.len());
    }
}
