//! Thin Bevy 0.20.1 application shell for Spacegame.
//!
//! Responsible ONLY for windowing, HDR Bloom camera, procedural neon vector meshes,
//! starfield, Gizmos overlays, transient combat VFX, and mapping raw OS input into `sim::PlayerInput`.

mod backdrop;
mod meshes;
mod save_io;
mod settings;
mod ui;

use bevy::camera::{Hdr, ScalingMode};
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::remote::{RemotePlugin, http::RemoteHttpPlugin};
use bevy::text::FontSize;
use bevy::ui::Pressed;
use bevy::ui_widgets::Button as UiButton;
use bevy::window::PrimaryWindow;
use domain::config::{
    PLAYER_SPAWN_POSITION, alien_display_name, is_sector_boss_or_elite, laser_ammo_stats,
};
use domain::loot::LootKind;
use domain::models::{AlienType, LaserAmmoType, WeaponArchetype};
use domain::progression::ShipHullId;
use domain::status_effects::StatusEffectKind;
use settings::{
    AppSettings, CAMERA_VIEWPORT_HEIGHT, DisplaySettingsPlugin, bloom_for_preset, load_settings,
    present_mode_for,
};
use sim::{
    AimState, Alien, AlienHitMessage, AmbientShip, AmbientShipKind, ChainLightningMessage,
    EmpBurstMessage, Health, HomingRocket, JumpGate, LaserProjectile, LootPickup,
    MineDetonatedMessage, MortarExplodedMessage, Player, PlayerDashMessage, PlayerInput,
    PlayerLoadout, Position2D, ProximityMine, RailgunFiredMessage, RocketExplodedMessage,
    SectorChangedMessage, Shield, ShieldDrainMessage, ShieldTether, ShipHullChangedMessage,
    SimPlugin, SniperTelegraph, StatusEffects, ThornsArcMessage, WorldConfig, to_bevy_vec2,
};
use ui::{GameUiPlugin, UiState, ui_blocks_world_input};

#[derive(Resource)]
struct VectorAssets {
    player_mesh: Handle<Mesh>,
    valkyrie_mesh: Handle<Mesh>,
    bastion_mesh: Handle<Mesh>,
    aegis_titan_mesh: Handle<Mesh>,
    player_core_mesh: Handle<Mesh>,
    bastion_bar_mesh: Handle<Mesh>,
    titan_core_mesh: Handle<Mesh>,
    swarmer_mesh: Handle<Mesh>,
    skirmisher_mesh: Handle<Mesh>,
    sniper_mesh: Handle<Mesh>,
    juggernaut_mesh: Handle<Mesh>,
    aegis_weaver_mesh: Handle<Mesh>,
    aegis_core_mesh: Handle<Mesh>,
    hive_carrier_mesh: Handle<Mesh>,
    mite_mesh: Handle<Mesh>,
    sapper_mesh: Handle<Mesh>,
    mine_mesh: Handle<Mesh>,
    freighter_mesh: Handle<Mesh>,
    patrol_drone_mesh: Handle<Mesh>,
    rocket_mesh: Handle<Mesh>,
    mortar_mesh: Handle<Mesh>,
    bonus_box_mesh: Handle<Mesh>,
    cargo_drop_mesh: Handle<Mesh>,
    gate_outer_ring_mesh: Handle<Mesh>,
    gate_inner_ring_mesh: Handle<Mesh>,
    gate_core_mesh: Handle<Mesh>,
    player_mat: Handle<ColorMaterial>,
    valkyrie_mat: Handle<ColorMaterial>,
    bastion_mat: Handle<ColorMaterial>,
    titan_mat: Handle<ColorMaterial>,
    player_core_mat: Handle<ColorMaterial>,
    aegis_core_mat: Handle<ColorMaterial>,
    freighter_mat: Handle<ColorMaterial>,
    freighter_glow_mat: Handle<ColorMaterial>,
    patrol_drone_mat: Handle<ColorMaterial>,
    rocket_mat: Handle<ColorMaterial>,
    mortar_mat: Handle<ColorMaterial>,
    bonus_box_mat: Handle<ColorMaterial>,
    cargo_drop_mat: Handle<ColorMaterial>,
    gate_outer_mat: Handle<ColorMaterial>,
    gate_inner_mat: Handle<ColorMaterial>,
    gate_core_mat: Handle<ColorMaterial>,
}

#[derive(Component)]
struct PlayerHullAccent;

#[derive(Component)]
struct NpcNameplate {
    target: Entity,
    y_offset: f32,
}

#[derive(Component)]
struct HasNameplate;

#[derive(Resource, Default)]
struct CameraShake {
    intensity: f32,
}

#[derive(Component)]
struct BaseTint(Color);

#[derive(Component)]
struct HitFlash(f32);

#[derive(Component)]
struct ExpandingRingVfx {
    origin: Vec2,
    max_radius: f32,
    elapsed: f32,
    duration: f32,
    color: Color,
}

#[derive(Component)]
struct BeamVfx {
    start: Vec2,
    end: Vec2,
    elapsed: f32,
    duration: f32,
    color: Color,
    jagged: bool,
}

#[derive(Component)]
struct ParticleVfx {
    velocity: Vec2,
    elapsed: f32,
    duration: f32,
    base_color: Color,
}

fn main() {
    let initial_settings = load_settings();

    App::new()
        .insert_resource(ClearColor(Color::srgb(0.015, 0.02, 0.05)))
        .init_resource::<CameraShake>()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Spacegame — Bevy 0.20 HDR".to_string(),
                present_mode: present_mode_for(initial_settings.fps_limit),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((RemotePlugin::default(), RemoteHttpPlugin::default()))
        .add_plugins((
            SimPlugin,
            DisplaySettingsPlugin {
                initial: initial_settings,
            },
            save_io::SavePersistencePlugin,
            GameUiPlugin,
        ))
        .add_systems(
            Startup,
            (
                setup_camera,
                init_vector_assets,
                backdrop::spawn_parallax_starfield,
                backdrop::spawn_initial_sector_backdrop,
            ),
        )
        .add_systems(
            Update,
            (
                follow_player_camera,
                backdrop::update_parallax_starfield,
                backdrop::rebuild_backdrop_on_sector_change,
                backdrop::animate_sector_backdrops.run_if(sim::systems::sim_is_playing),
                bridge_os_input,
                (
                    attach_player_visuals,
                    swap_player_hull_visuals_on_change,
                    attach_alien_visuals,
                    attach_mine_visuals,
                    attach_ambient_ship_visuals,
                    attach_projectile_visuals,
                    attach_rocket_visuals,
                    attach_jump_gate_visuals,
                    attach_loot_visuals,
                    spawn_npc_nameplates,
                ),
                sync_player_orientation_and_thrusters.run_if(sim::systems::sim_is_playing),
                animate_gates_and_loot_visuals.run_if(sim::systems::sim_is_playing),
                animate_mines_and_weavers.run_if(sim::systems::sim_is_playing),
                sync_npc_nameplates,
                spawn_combat_vfx_from_messages,
                spawn_rocket_ember_trails.run_if(sim::systems::sim_is_playing),
                update_alien_tints_and_hit_flash.run_if(sim::systems::sim_is_playing),
                tick_and_draw_vfx.run_if(sim::systems::sim_is_playing),
                backdrop::draw_sector_grid_gizmos,
                draw_world_gizmos,
            )
                .chain(),
        )
        .run();
}

fn setup_camera(mut commands: Commands, settings: Res<AppSettings>) {
    let spawn = to_bevy_vec2(PLAYER_SPAWN_POSITION);
    let projection = Projection::Orthographic(OrthographicProjection {
        scaling_mode: ScalingMode::FixedVertical {
            viewport_height: CAMERA_VIEWPORT_HEIGHT,
        },
        scale: settings.camera_zoom,
        ..OrthographicProjection::default_2d()
    });
    let mut cam = commands.spawn((
        Camera2d,
        Hdr,
        projection,
        Transform::from_xyz(spawn.x, spawn.y, 0.0),
    ));
    if let Some(bloom) = bloom_for_preset(settings.bloom_preset) {
        cam.insert(bloom);
    }
}

fn init_vector_assets(
    mut commands: Commands,
    mut mesh_assets: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    commands.insert_resource(VectorAssets {
        player_mesh: mesh_assets.add(meshes::build_player_ship_mesh()),
        valkyrie_mesh: mesh_assets.add(meshes::build_valkyrie_ship_mesh()),
        bastion_mesh: mesh_assets.add(meshes::build_bastion_ship_mesh()),
        aegis_titan_mesh: mesh_assets.add(meshes::build_aegis_titan_ship_mesh()),
        player_core_mesh: mesh_assets.add(Circle::new(5.5)),
        bastion_bar_mesh: mesh_assets.add(Rectangle::new(5.0, 14.0)),
        titan_core_mesh: mesh_assets.add(Circle::new(10.0)),
        swarmer_mesh: mesh_assets.add(meshes::build_swarmer_mesh()),
        skirmisher_mesh: mesh_assets.add(meshes::build_skirmisher_mesh()),
        sniper_mesh: mesh_assets.add(meshes::build_sniper_mesh()),
        juggernaut_mesh: mesh_assets.add(meshes::build_juggernaut_mesh()),
        aegis_weaver_mesh: mesh_assets.add(meshes::build_aegis_weaver_mesh()),
        aegis_core_mesh: mesh_assets.add(Circle::new(6.5)),
        hive_carrier_mesh: mesh_assets.add(meshes::build_hive_carrier_mesh()),
        mite_mesh: mesh_assets.add(meshes::build_mite_mesh()),
        sapper_mesh: mesh_assets.add(meshes::build_sapper_mesh()),
        mine_mesh: mesh_assets.add(RegularPolygon::new(10.0, 8)),
        freighter_mesh: mesh_assets.add(meshes::build_cargo_freighter_mesh()),
        patrol_drone_mesh: mesh_assets.add(meshes::build_base_patrol_drone_mesh()),
        rocket_mesh: mesh_assets.add(meshes::build_rocket_mesh()),
        mortar_mesh: mesh_assets.add(Circle::new(9.0)),
        bonus_box_mesh: mesh_assets.add(meshes::build_bonus_box_mesh()),
        cargo_drop_mesh: mesh_assets.add(meshes::build_cargo_drop_mesh()),
        gate_outer_ring_mesh: mesh_assets.add(Annulus::new(94.0, 106.0)),
        gate_inner_ring_mesh: mesh_assets.add(Annulus::new(62.0, 72.0)),
        gate_core_mesh: mesh_assets.add(Circle::new(26.0)),
        player_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.45, 2.1, 2.8))),
        valkyrie_mat: materials.add(ColorMaterial::from_color(Color::srgb(1.4, 2.6, 3.2))),
        bastion_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.55, 1.8, 2.4))),
        titan_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.45, 1.5, 2.9))),
        player_core_mat: materials.add(ColorMaterial::from_color(Color::srgb(2.6, 3.2, 3.8))),
        aegis_core_mat: materials.add(ColorMaterial::from_color(Color::srgb(1.4, 3.2, 3.2))),
        freighter_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.55, 0.85, 1.15))),
        freighter_glow_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.35, 1.8, 2.4))),
        patrol_drone_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.35, 1.9, 1.6))),
        rocket_mat: materials.add(ColorMaterial::from_color(Color::srgb(3.2, 1.4, 0.25))),
        mortar_mat: materials.add(ColorMaterial::from_color(Color::srgb(3.2, 1.3, 0.25))),
        bonus_box_mat: materials.add(ColorMaterial::from_color(Color::srgb(2.8, 2.3, 0.45))),
        cargo_drop_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.45, 2.7, 1.5))),
        gate_outer_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.30, 2.4, 3.2))),
        gate_inner_mat: materials.add(ColorMaterial::from_color(Color::srgb(1.9, 0.45, 3.2))),
        gate_core_mat: materials.add(ColorMaterial::from_color(Color::srgba(
            0.35, 1.6, 2.4, 0.35,
        ))),
    });
}

#[allow(clippy::too_many_arguments)]
fn bridge_os_input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    ui_state: Res<UiState>,
    ui_hovered: Query<(&Hovered, Has<Pressed>), With<UiButton>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    camera_q: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    mut player_input: ResMut<PlayerInput>,
) {
    let blocked_by_ui = ui_blocks_world_input(&ui_state, &ui_hovered);

    let up = keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp);
    let down = keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown);
    let left = keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft);
    let right = keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight);

    player_input.move_axis = if blocked_by_ui {
        Vec2::ZERO
    } else {
        Vec2::new(
            (i8::from(right) - i8::from(left)) as f32,
            (i8::from(up) - i8::from(down)) as f32,
        )
    };

    // Primary fire: Left Mouse Button only (suppressed when hovering/clicking UI or modal open)
    player_input.fire_primary = !blocked_by_ui && mouse_buttons.pressed(MouseButton::Left);

    // Homing Rocket Salvo: Spacebar, Right-Click, or F (suppressed when UI blocks input)
    if !blocked_by_ui
        && (keys.just_pressed(KeyCode::Space)
            || mouse_buttons.just_pressed(MouseButton::Right)
            || keys.just_pressed(KeyCode::KeyF))
    {
        player_input.launch_rockets_pressed = true;
    }

    // Micro-Warp Dash: Shift
    if !blocked_by_ui
        && (keys.just_pressed(KeyCode::ShiftLeft) || keys.just_pressed(KeyCode::ShiftRight))
    {
        player_input.dash_pressed = true;
    }

    // EMP Shockwave: E
    if !blocked_by_ui && keys.just_pressed(KeyCode::KeyE) {
        player_input.emp_pressed = true;
    }

    // Jump Gate Activation: J
    if !blocked_by_ui && keys.just_pressed(KeyCode::KeyJ) {
        player_input.jump_gate_pressed = true;
    }

    // Elemental Ammo selection: 1–5
    if keys.just_pressed(KeyCode::Digit1) {
        player_input.selected_ammo = LaserAmmoType::Plasma;
    } else if keys.just_pressed(KeyCode::Digit2) {
        player_input.selected_ammo = LaserAmmoType::Cryo;
    } else if keys.just_pressed(KeyCode::Digit3) {
        player_input.selected_ammo = LaserAmmoType::Acid;
    } else if keys.just_pressed(KeyCode::Digit4) {
        player_input.selected_ammo = LaserAmmoType::Arc;
    } else if keys.just_pressed(KeyCode::Digit5) {
        player_input.selected_ammo = LaserAmmoType::Sab;
    }

    // Quick-test weapon archetype hotkeys: F1–F4 (press same key again or F5 to reset to loadout)
    let hotkey_archetype = if keys.just_pressed(KeyCode::F1) {
        Some(WeaponArchetype::Pulse)
    } else if keys.just_pressed(KeyCode::F2) {
        Some(WeaponArchetype::Flak)
    } else if keys.just_pressed(KeyCode::F3) {
        Some(WeaponArchetype::Railgun)
    } else if keys.just_pressed(KeyCode::F4) {
        Some(WeaponArchetype::Mortar)
    } else {
        None
    };
    if let Some(arch) = hotkey_archetype {
        player_input.weapon_archetype_override =
            if player_input.weapon_archetype_override == Some(arch) {
                None
            } else {
                Some(arch)
            };
    } else if keys.just_pressed(KeyCode::F5) {
        player_input.weapon_archetype_override = None;
    }

    if let (Ok(window), Ok((camera, cam_transform))) = (window_q.single(), camera_q.single())
        && let Some(cursor_pos) = window.cursor_position()
        && let Ok(world_pos) = camera.viewport_to_world_2d(cam_transform, cursor_pos)
    {
        player_input.aim_world_pos = world_pos;
    }
}

fn apply_player_hull_visuals(
    commands: &mut Commands,
    entity: Entity,
    hull: ShipHullId,
    assets: &VectorAssets,
) {
    let (mesh, mat) = match hull {
        ShipHullId::DartMk1 => (assets.player_mesh.clone(), assets.player_mat.clone()),
        ShipHullId::Valkyrie => (assets.valkyrie_mesh.clone(), assets.valkyrie_mat.clone()),
        ShipHullId::Bastion => (assets.bastion_mesh.clone(), assets.bastion_mat.clone()),
        ShipHullId::AegisTitan => (assets.aegis_titan_mesh.clone(), assets.titan_mat.clone()),
    };

    commands
        .entity(entity)
        .insert((Mesh2d(mesh), MeshMaterial2d(mat)))
        .with_children(|parent| match hull {
            ShipHullId::DartMk1 => {
                parent.spawn((
                    PlayerHullAccent,
                    Mesh2d(assets.player_core_mesh.clone()),
                    MeshMaterial2d(assets.player_core_mat.clone()),
                    Transform::from_xyz(-8.0, 0.0, 0.5),
                ));
            }
            ShipHullId::Valkyrie => {
                for y in [-8.0_f32, 8.0_f32] {
                    parent.spawn((
                        PlayerHullAccent,
                        Mesh2d(assets.player_core_mesh.clone()),
                        MeshMaterial2d(assets.player_core_mat.clone()),
                        Transform::from_xyz(-16.0, y, 0.5).with_scale(Vec3::splat(0.75)),
                    ));
                }
            }
            ShipHullId::Bastion => {
                parent.spawn((
                    PlayerHullAccent,
                    Mesh2d(assets.bastion_bar_mesh.clone()),
                    MeshMaterial2d(assets.player_core_mat.clone()),
                    Transform::from_xyz(24.0, 0.0, 0.5),
                ));
                parent.spawn((
                    PlayerHullAccent,
                    Mesh2d(assets.player_core_mesh.clone()),
                    MeshMaterial2d(assets.player_core_mat.clone()),
                    Transform::from_xyz(-16.0, 0.0, 0.5),
                ));
            }
            ShipHullId::AegisTitan => {
                parent.spawn((
                    PlayerHullAccent,
                    Mesh2d(assets.titan_core_mesh.clone()),
                    MeshMaterial2d(assets.player_core_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.5),
                ));
                for y in [-24.0_f32, 24.0_f32] {
                    parent.spawn((
                        PlayerHullAccent,
                        Mesh2d(assets.player_core_mesh.clone()),
                        MeshMaterial2d(assets.aegis_core_mat.clone()),
                        Transform::from_xyz(-4.0, y, 0.5),
                    ));
                }
            }
        });
}

fn attach_player_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    loadout: Res<PlayerLoadout>,
    player_q: Query<Entity, (With<Player>, Without<Mesh2d>)>,
) {
    for entity in &player_q {
        apply_player_hull_visuals(&mut commands, entity, loadout.active_hull, &assets);
    }
}

fn swap_player_hull_visuals_on_change(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    mut hull_msgs: MessageReader<ShipHullChangedMessage>,
    player_q: Query<(Entity, &Position2D), With<Player>>,
    accents_q: Query<Entity, With<PlayerHullAccent>>,
) {
    let Some(last) = hull_msgs.read().last().copied() else {
        return;
    };
    let Ok((player_entity, pos)) = player_q.single() else {
        return;
    };
    for accent in &accents_q {
        commands.entity(accent).despawn();
    }
    apply_player_hull_visuals(&mut commands, player_entity, last.hull, &assets);

    commands.spawn(ExpandingRingVfx {
        origin: pos.0,
        max_radius: 130.0,
        elapsed: 0.0,
        duration: 0.36,
        color: Color::srgb(0.45, 2.8, 3.6),
    });
}

fn attach_alien_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    alien_q: Query<(Entity, &Alien), Without<Mesh2d>>,
) {
    for (entity, alien) in &alien_q {
        let (mesh, tint) = match alien.alien_type {
            AlienType::Swarmer => (assets.swarmer_mesh.clone(), Color::srgb(2.6, 0.75, 0.25)),
            AlienType::Skirmisher => (assets.skirmisher_mesh.clone(), Color::srgb(2.5, 2.0, 0.35)),
            AlienType::Sniper => (assets.sniper_mesh.clone(), Color::srgb(2.8, 0.25, 0.45)),
            AlienType::Juggernaut => (assets.juggernaut_mesh.clone(), Color::srgb(2.2, 0.35, 2.6)),
            AlienType::AegisWeaver => (
                assets.aegis_weaver_mesh.clone(),
                Color::srgb(0.25, 2.6, 2.5),
            ),
            AlienType::HiveCarrier => (
                assets.hive_carrier_mesh.clone(),
                Color::srgb(2.3, 0.35, 2.4),
            ),
            AlienType::Mite => (assets.mite_mesh.clone(), Color::srgb(3.0, 0.55, 0.20)),
            AlienType::Sapper => (assets.sapper_mesh.clone(), Color::srgb(2.8, 1.35, 0.25)),
        };

        let mat = materials.add(ColorMaterial::from_color(tint));
        let mut cmd = commands.entity(entity);
        cmd.insert((Mesh2d(mesh), MeshMaterial2d(mat), BaseTint(tint)));
        if alien.alien_type == AlienType::AegisWeaver {
            cmd.with_children(|parent| {
                parent.spawn((
                    Mesh2d(assets.aegis_core_mesh.clone()),
                    MeshMaterial2d(assets.aegis_core_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.4),
                ));
            });
        }
    }
}

fn attach_mine_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    mine_q: Query<Entity, (With<ProximityMine>, Without<Mesh2d>)>,
) {
    for entity in &mine_q {
        let mat = materials.add(ColorMaterial::from_color(Color::srgb(1.1, 0.12, 0.16)));
        commands
            .entity(entity)
            .insert((Mesh2d(assets.mine_mesh.clone()), MeshMaterial2d(mat)));
    }
}

fn attach_ambient_ship_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    ship_q: Query<(Entity, &AmbientShip), Without<Mesh2d>>,
) {
    for (entity, ship) in &ship_q {
        match ship.kind {
            AmbientShipKind::CargoFreighter => {
                commands
                    .entity(entity)
                    .insert((
                        Mesh2d(assets.freighter_mesh.clone()),
                        MeshMaterial2d(assets.freighter_mat.clone()),
                    ))
                    .with_children(|parent| {
                        parent.spawn((
                            Mesh2d(assets.player_core_mesh.clone()),
                            MeshMaterial2d(assets.freighter_glow_mat.clone()),
                            Transform::from_xyz(-30.0, 0.0, 0.3),
                        ));
                    });
            }
            AmbientShipKind::BasePatrolDrone => {
                commands.entity(entity).insert((
                    Mesh2d(assets.patrol_drone_mesh.clone()),
                    MeshMaterial2d(assets.patrol_drone_mat.clone()),
                ));
            }
        }
    }
}

fn animate_mines_and_weavers(
    time: Res<Time>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    mut mine_q: Query<(
        &ProximityMine,
        &MeshMaterial2d<ColorMaterial>,
        &mut Transform,
    )>,
    mut weaver_q: Query<(&Alien, &mut Transform), Without<ProximityMine>>,
) {
    let elapsed = time.elapsed_secs();
    let dt = time.delta_secs();

    for (mine, mat_handle, mut transform) in &mut mine_q {
        transform.rotate_z(1.4 * dt);
        let armed = mine.arm_timer <= 0.0;
        if let Some(mut mat) = materials.get_mut(&mat_handle.0) {
            if armed {
                let flash = 0.5 + 0.5 * (elapsed * 14.0).sin();
                mat.color = Color::srgb(1.6 + 2.2 * flash, 0.12 + 0.25 * flash, 0.16 + 0.2 * flash);
            } else {
                mat.color = Color::srgb(0.85, 0.14, 0.18);
            }
        }
    }

    for (alien, mut transform) in &mut weaver_q {
        if alien.alien_type == AlienType::AegisWeaver {
            transform.rotation = Quat::from_rotation_z(elapsed * 1.8);
        }
    }
}

#[allow(clippy::type_complexity)]
fn spawn_npc_nameplates(
    mut commands: Commands,
    alien_q: Query<(Entity, &Alien, &Position2D), Without<HasNameplate>>,
    ambient_q: Query<(Entity, &AmbientShip, &Position2D), Without<HasNameplate>>,
) {
    for (entity, alien, pos) in &alien_q {
        commands.entity(entity).insert(HasNameplate);
        let label = alien_display_name(alien.alien_type);
        let color = if is_sector_boss_or_elite(alien.alien_type) {
            Color::srgb(0.95, 0.38, 0.52)
        } else {
            Color::srgb(0.95, 0.72, 0.35)
        };
        let y_offset = match alien.alien_type {
            AlienType::Mite => 20.0,
            AlienType::Juggernaut | AlienType::HiveCarrier => 52.0,
            _ => 34.0,
        };
        commands.spawn((
            NpcNameplate {
                target: entity,
                y_offset,
            },
            Text2d::new(label),
            TextFont {
                font_size: FontSize::Px(11.5),
                ..default()
            },
            TextColor(color),
            Transform::from_xyz(pos.0.x, pos.0.y - y_offset, 12.0),
        ));
    }

    for (entity, ship, pos) in &ambient_q {
        commands.entity(entity).insert(HasNameplate);
        let (label, y_offset) = match ship.kind {
            AmbientShipKind::CargoFreighter => ("CARGO FREIGHTER", 28.0),
            AmbientShipKind::BasePatrolDrone => ("BASE PATROL", 24.0),
        };
        commands.spawn((
            NpcNameplate {
                target: entity,
                y_offset,
            },
            Text2d::new(label),
            TextFont {
                font_size: FontSize::Px(11.0),
                ..default()
            },
            TextColor(Color::srgb(0.62, 0.78, 0.85)),
            Transform::from_xyz(pos.0.x, pos.0.y - y_offset, 12.0),
        ));
    }
}

#[allow(clippy::type_complexity)]
fn sync_npc_nameplates(
    mut commands: Commands,
    alien_q: Query<(&Alien, &Position2D, &StatusEffects), Without<NpcNameplate>>,
    ambient_q: Query<&Position2D, (With<AmbientShip>, Without<NpcNameplate>)>,
    mut plates_q: Query<(Entity, &NpcNameplate, &mut Transform, &mut Text2d)>,
) {
    for (plate_entity, plate, mut transform, mut text) in &mut plates_q {
        if let Ok((alien, pos, status)) = alien_q.get(plate.target) {
            transform.translation.x = pos.0.x;
            transform.translation.y = pos.0.y - plate.y_offset;
            transform.rotation = Quat::IDENTITY;

            let base = alien_display_name(alien.alien_type);
            let chilled = status
                .active
                .iter()
                .any(|e| e.kind == StatusEffectKind::Chill && e.remaining_ms > 0.0);
            let corroded = status
                .active
                .iter()
                .any(|e| e.kind == StatusEffectKind::Corrode && e.remaining_ms > 0.0);

            let desired = match (chilled, corroded) {
                (true, true) => format!("{base} [CHILL][ACID]"),
                (true, false) => format!("{base} [CHILL]"),
                (false, true) => format!("{base} [ACID]"),
                (false, false) => base.to_string(),
            };
            if text.0 != desired {
                text.0 = desired;
            }
        } else if let Ok(pos) = ambient_q.get(plate.target) {
            transform.translation.x = pos.0.x;
            transform.translation.y = pos.0.y - plate.y_offset;
            transform.rotation = Quat::IDENTITY;
        } else {
            commands.entity(plate_entity).despawn();
        }
    }
}

#[allow(clippy::type_complexity)]
fn attach_projectile_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    proj_q: Query<(Entity, &LaserProjectile), (Without<Sprite>, Without<Mesh2d>)>,
) {
    for (entity, proj) in &proj_q {
        let base_color = if proj.owner_is_player {
            hdr_hex_color(laser_ammo_stats(proj.ammo_type).color, 2.4)
        } else {
            Color::srgb(0.4, 2.4, 0.6)
        };

        if proj.is_mortar {
            commands.entity(entity).insert((
                Mesh2d(assets.mortar_mesh.clone()),
                MeshMaterial2d(assets.mortar_mat.clone()),
            ));
        } else {
            commands
                .entity(entity)
                .insert(Sprite::from_color(base_color, Vec2::new(36.0, 4.5)));
        }
    }
}

fn attach_rocket_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    rocket_q: Query<Entity, (With<HomingRocket>, Without<Mesh2d>)>,
) {
    for entity in &rocket_q {
        commands.entity(entity).insert((
            Mesh2d(assets.rocket_mesh.clone()),
            MeshMaterial2d(assets.rocket_mat.clone()),
        ));
    }
}

fn attach_jump_gate_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    gate_q: Query<Entity, (With<JumpGate>, Without<Mesh2d>)>,
) {
    for entity in &gate_q {
        commands
            .entity(entity)
            .insert((
                Mesh2d(assets.gate_outer_ring_mesh.clone()),
                MeshMaterial2d(assets.gate_outer_mat.clone()),
            ))
            .with_children(|parent| {
                parent.spawn((
                    Mesh2d(assets.gate_inner_ring_mesh.clone()),
                    MeshMaterial2d(assets.gate_inner_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.5),
                ));
                parent.spawn((
                    Mesh2d(assets.gate_core_mesh.clone()),
                    MeshMaterial2d(assets.gate_core_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.2),
                ));
            });
    }
}

fn attach_loot_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    loot_q: Query<(Entity, &LootPickup), Without<Mesh2d>>,
) {
    for (entity, pickup) in &loot_q {
        let (mesh, mat) = match pickup.kind {
            LootKind::BonusBox => (assets.bonus_box_mesh.clone(), assets.bonus_box_mat.clone()),
            LootKind::CargoDrop => (
                assets.cargo_drop_mesh.clone(),
                assets.cargo_drop_mat.clone(),
            ),
        };
        commands
            .entity(entity)
            .insert((Mesh2d(mesh), MeshMaterial2d(mat)));
    }
}

fn animate_gates_and_loot_visuals(
    time: Res<Time>,
    mut loot_q: Query<(&LootPickup, &mut Transform), Without<JumpGate>>,
    mut gate_q: Query<&mut Transform, With<JumpGate>>,
) {
    let dt = time.delta_secs();
    let elapsed = time.elapsed_secs();

    for (pickup, mut transform) in &mut loot_q {
        let spin_speed = match pickup.kind {
            LootKind::BonusBox => 1.8,
            LootKind::CargoDrop => 2.6,
        };
        transform.rotate_z(spin_speed * dt);
        let pulse = 1.0 + 0.10 * (elapsed * 4.0).sin();
        transform.scale = Vec3::splat(pulse);
    }

    for mut transform in &mut gate_q {
        transform.rotate_z(0.55 * dt);
    }
}

fn sync_player_orientation_and_thrusters(
    mut commands: Commands,
    input: Res<PlayerInput>,
    mut player_q: Query<(&Position2D, &AimState, &mut Transform), With<Player>>,
) {
    let Ok((pos, aim, mut transform)) = player_q.single_mut() else {
        return;
    };
    transform.rotation = Quat::from_rotation_z(aim.angle);

    // Emit subtle glowing thruster exhaust when flying with WASD
    if input.move_axis.length_squared() > 0.01 {
        let back = Vec2::new(-aim.angle.cos(), -aim.angle.sin());
        let spawn = pos.0 + back * 18.0;
        commands.spawn((
            Sprite::from_color(Color::srgb(0.4, 2.2, 3.2), Vec2::splat(4.5)),
            Transform::from_xyz(spawn.x, spawn.y, 7.0),
            ParticleVfx {
                velocity: back * 90.0,
                elapsed: 0.0,
                duration: 0.16,
                base_color: Color::srgb(0.4, 2.2, 3.2),
            },
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_combat_vfx_from_messages(
    mut commands: Commands,
    settings: Res<AppSettings>,
    mut shake: ResMut<CameraShake>,
    mut hit_msgs: MessageReader<AlienHitMessage>,
    mut dash_msgs: MessageReader<PlayerDashMessage>,
    mut rocket_msgs: MessageReader<RocketExplodedMessage>,
    mut emp_msgs: MessageReader<EmpBurstMessage>,
    mut railgun_msgs: MessageReader<RailgunFiredMessage>,
    mut mortar_msgs: MessageReader<MortarExplodedMessage>,
    mut chain_msgs: MessageReader<ChainLightningMessage>,
    mut drain_msgs: MessageReader<ShieldDrainMessage>,
    mut thorns_msgs: MessageReader<ThornsArcMessage>,
    mut sector_msgs: MessageReader<SectorChangedMessage>,
    mut mine_msgs: MessageReader<MineDetonatedMessage>,
) {
    for msg in hit_msgs.read() {
        commands.entity(msg.alien_entity).try_insert(HitFlash(0.05));
    }

    for msg in dash_msgs.read() {
        // Spawn cyan afterimage trail along the dash path
        for i in 0..5 {
            let t = i as f32 / 4.0;
            let p = msg.start.lerp(msg.end, t);
            commands.spawn((
                Sprite::from_color(Color::srgba(0.3, 2.4, 3.2, 0.75), Vec2::splat(12.0)),
                Transform::from_xyz(p.x, p.y, 6.0),
                ParticleVfx {
                    velocity: Vec2::ZERO,
                    elapsed: 0.0,
                    duration: 0.25,
                    base_color: Color::srgb(0.3, 2.4, 3.2),
                },
            ));
        }
    }

    for msg in rocket_msgs.read() {
        commands.spawn(ExpandingRingVfx {
            origin: msg.pos,
            max_radius: 55.0,
            elapsed: 0.0,
            duration: 0.28,
            color: Color::srgb(3.2, 1.3, 0.2),
        });
    }

    for msg in emp_msgs.read() {
        commands.spawn(ExpandingRingVfx {
            origin: msg.pos,
            max_radius: msg.radius,
            elapsed: 0.0,
            duration: 0.45,
            color: Color::srgb(0.3, 2.6, 3.4),
        });
    }

    for msg in railgun_msgs.read() {
        commands.spawn(BeamVfx {
            start: msg.start,
            end: msg.end,
            elapsed: 0.0,
            duration: 0.22,
            color: Color::srgb(1.4, 3.0, 3.6),
            jagged: false,
        });
        if settings.screen_shake {
            shake.intensity = shake.intensity.max(7.0);
        }
    }

    for msg in mortar_msgs.read() {
        commands.spawn(ExpandingRingVfx {
            origin: msg.pos,
            max_radius: msg.radius,
            elapsed: 0.0,
            duration: 0.35,
            color: Color::srgb(3.2, 1.1, 0.2),
        });
    }

    for msg in chain_msgs.read() {
        commands.spawn(BeamVfx {
            start: msg.from,
            end: msg.to,
            elapsed: 0.0,
            duration: 0.2,
            color: Color::srgb(3.2, 2.6, 0.4),
            jagged: true,
        });
    }

    for msg in drain_msgs.read() {
        commands.spawn(BeamVfx {
            start: msg.from,
            end: msg.to,
            elapsed: 0.0,
            duration: 0.22,
            color: Color::srgb(2.2, 0.4, 3.2),
            jagged: false,
        });
    }

    for msg in thorns_msgs.read() {
        commands.spawn(BeamVfx {
            start: msg.from,
            end: msg.to,
            elapsed: 0.0,
            duration: 0.22,
            color: Color::srgb(0.3, 2.8, 3.4),
            jagged: true,
        });
    }

    for msg in sector_msgs.read() {
        commands.spawn(ExpandingRingVfx {
            origin: msg.arrival_pos,
            max_radius: 280.0,
            elapsed: 0.0,
            duration: 0.55,
            color: Color::srgb(0.45, 2.8, 3.6),
        });
        commands.spawn(ExpandingRingVfx {
            origin: msg.arrival_pos,
            max_radius: 190.0,
            elapsed: 0.0,
            duration: 0.42,
            color: Color::srgb(2.2, 0.5, 3.4),
        });
    }

    for msg in mine_msgs.read() {
        commands.spawn(ExpandingRingVfx {
            origin: msg.pos,
            max_radius: msg.radius,
            elapsed: 0.0,
            duration: 0.38,
            color: Color::srgb(3.4, 0.25, 0.30),
        });
    }
}

fn spawn_rocket_ember_trails(mut commands: Commands, rockets: Query<(&Position2D, &HomingRocket)>) {
    for (pos, rocket) in &rockets {
        let back = Vec2::new(-rocket.angle.cos(), -rocket.angle.sin());
        commands.spawn((
            Sprite::from_color(Color::srgb(3.0, 1.1, 0.2), Vec2::splat(3.5)),
            Transform::from_xyz(pos.0.x, pos.0.y, 7.5),
            ParticleVfx {
                velocity: back * 45.0,
                elapsed: 0.0,
                duration: 0.22,
                base_color: Color::srgb(3.0, 1.1, 0.2),
            },
        ));
    }
}

#[allow(clippy::type_complexity)]
fn update_alien_tints_and_hit_flash(
    mut commands: Commands,
    time: Res<Time>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    mut alien_q: Query<(
        Entity,
        &MeshMaterial2d<ColorMaterial>,
        &BaseTint,
        &StatusEffects,
        Option<&mut HitFlash>,
    )>,
) {
    let dt = time.delta_secs();
    for (entity, mat_handle, base_tint, status, hit_flash) in &mut alien_q {
        let mut is_flashing = false;
        if let Some(mut flash) = hit_flash {
            flash.0 -= dt;
            if flash.0 <= 0.0 {
                commands.entity(entity).remove::<HitFlash>();
            } else {
                is_flashing = true;
            }
        }

        if let Some(mut mat) = materials.get_mut(&mat_handle.0) {
            if is_flashing {
                mat.color = Color::srgb(4.0, 4.0, 4.0);
            } else if status
                .active
                .iter()
                .any(|e| e.kind == StatusEffectKind::Chill && e.remaining_ms > 0.0)
            {
                mat.color = Color::srgb(0.4, 2.4, 3.2);
            } else if status
                .active
                .iter()
                .any(|e| e.kind == StatusEffectKind::Corrode && e.remaining_ms > 0.0)
            {
                mat.color = Color::srgb(0.6, 2.8, 0.4);
            } else {
                mat.color = base_tint.0;
            }
        }
    }
}

fn tick_and_draw_vfx(
    mut commands: Commands,
    time: Res<Time>,
    mut gizmos: Gizmos,
    mut rings: Query<(Entity, &mut ExpandingRingVfx)>,
    mut beams: Query<(Entity, &mut BeamVfx)>,
    mut particles: Query<(Entity, &mut ParticleVfx, &mut Transform, &mut Sprite)>,
) {
    let dt = time.delta_secs();

    for (entity, mut ring) in &mut rings {
        ring.elapsed += dt;
        let t = (ring.elapsed / ring.duration).clamp(0.0, 1.0);
        let radius = ring.max_radius * t;
        let alpha = 1.0 - t;
        let color = ring.color.with_alpha(alpha);
        gizmos.circle_2d(Isometry2d::from_translation(ring.origin), radius, color);
        if ring.elapsed >= ring.duration {
            commands.entity(entity).despawn();
        }
    }

    for (entity, mut beam) in &mut beams {
        beam.elapsed += dt;
        let t = (beam.elapsed / beam.duration).clamp(0.0, 1.0);
        let color = beam.color.with_alpha(1.0 - t);
        if beam.jagged {
            // 3-segment jagged lightning bolt
            let dir = beam.end - beam.start;
            let perp = Vec2::new(-dir.y, dir.x).normalize_or_zero();
            let p1 = beam.start.lerp(beam.end, 0.33) + perp * 12.0;
            let p2 = beam.start.lerp(beam.end, 0.66) - perp * 12.0;
            gizmos.line_2d(beam.start, p1, color);
            gizmos.line_2d(p1, p2, color);
            gizmos.line_2d(p2, beam.end, color);
        } else {
            gizmos.line_2d(beam.start, beam.end, color);
        }
        if beam.elapsed >= beam.duration {
            commands.entity(entity).despawn();
        }
    }

    for (entity, mut particle, mut transform, mut sprite) in &mut particles {
        particle.elapsed += dt;
        let t = (particle.elapsed / particle.duration).clamp(0.0, 1.0);
        transform.translation.x += particle.velocity.x * dt;
        transform.translation.y += particle.velocity.y * dt;
        sprite.color = particle.base_color.with_alpha(1.0 - t);
        if particle.elapsed >= particle.duration {
            commands.entity(entity).despawn();
        }
    }
}

fn follow_player_camera(
    time: Res<Time>,
    settings: Res<AppSettings>,
    mut shake: ResMut<CameraShake>,
    mut sector_msgs: MessageReader<SectorChangedMessage>,
    player_q: Query<&Position2D, With<Player>>,
    mut camera_q: Query<&mut Transform, With<Camera2d>>,
) {
    let (Ok(player_pos), Ok(mut cam_transform)) = (player_q.single(), camera_q.single_mut()) else {
        return;
    };

    if let Some(last_warp) = sector_msgs.read().last() {
        cam_transform.translation.x = last_warp.arrival_pos.x;
        cam_transform.translation.y = last_warp.arrival_pos.y;
        return;
    }

    let dt = time.delta_secs();
    let smoothing = 1.0 - (-10.0 * dt).exp();
    let current = cam_transform.translation.truncate();
    let mut next = current.lerp(player_pos.0, smoothing);

    if !settings.screen_shake {
        shake.intensity = 0.0;
    } else if shake.intensity > 0.05 {
        let phase = time.elapsed_secs() * 55.0;
        next.x += phase.sin() * shake.intensity;
        next.y += (phase * 1.37).cos() * shake.intensity;
        shake.intensity = (shake.intensity - dt * 35.0).max(0.0);
    }

    cam_transform.translation.x = next.x;
    cam_transform.translation.y = next.y;
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn draw_world_gizmos(
    time: Res<Time>,
    mut gizmos: Gizmos,
    config: Res<WorldConfig>,
    player_q: Query<(&Position2D, &AimState, &Health, &Shield), With<Player>>,
    alien_q: Query<
        (
            &Alien,
            &Position2D,
            &Health,
            &Shield,
            Option<&SniperTelegraph>,
            Option<&ShieldTether>,
        ),
        With<Alien>,
    >,
    gate_q: Query<(&Position2D, &JumpGate)>,
    loot_q: Query<(&Position2D, &LootPickup)>,
    mine_q: Query<(&Position2D, &ProximityMine)>,
) {
    if config.has_safe_zone {
        let safe_zone = config.safe_zone_rect();
        let safe_center = to_bevy_vec2(safe_zone.center());
        gizmos.rect_2d(
            Isometry2d::from_translation(safe_center),
            Vec2::new(safe_zone.width, safe_zone.height),
            Color::srgba(0.15, 1.8, 0.85, 0.7),
        );
    }

    // Rotating concentric Jump Gate energy spokes & interaction rings
    let t = time.elapsed_secs();
    for (gate_pos, gate) in &gate_q {
        let center = gate_pos.0;
        gizmos.circle_2d(
            Isometry2d::from_translation(center),
            gate.radius,
            Color::srgba(0.30, 2.2, 3.0, 0.35),
        );
        for i in 0..4 {
            let angle = t * 1.15 + (i as f32) * std::f32::consts::FRAC_PI_2;
            let dir = Vec2::new(angle.cos(), angle.sin());
            gizmos.line_2d(
                center + dir * 74.0,
                center + dir * 94.0,
                Color::srgb(0.45, 2.6, 3.4),
            );
            let inner_angle = -t * 1.65 + (i as f32) * std::f32::consts::FRAC_PI_2;
            let inner_dir = Vec2::new(inner_angle.cos(), inner_angle.sin());
            gizmos.line_2d(
                center + inner_dir * 32.0,
                center + inner_dir * 60.0,
                Color::srgb(2.1, 0.5, 3.2),
            );
        }
    }

    if let Ok((pos, aim, health, shield)) = player_q.single() {
        draw_status_bars(&mut gizmos, pos.0, 44.0, health, shield);

        // Glowing cyan tractor-beam tether to any pickup currently being pulled
        for (loot_pos, pickup) in &loot_q {
            if pickup.is_being_pulled {
                gizmos.line_2d(pos.0, loot_pos.0, Color::srgba(0.25, 2.5, 3.4, 0.85));
            }
        }

        let to_cursor = aim.target_world - pos.0;
        let clamped_dist = to_cursor.length().min(config.shooting_range);
        if clamped_dist > 10.0 {
            let sight_end = pos.0 + to_cursor.normalize_or_zero() * clamped_dist;
            gizmos.line_2d(pos.0, sight_end, Color::srgba(0.2, 1.6, 2.0, 0.2));
        }

        let reticle = aim.target_world;
        let cyan = Color::srgb(0.3, 2.2, 2.8);
        gizmos.circle_2d(Isometry2d::from_translation(reticle), 10.0, cyan);
        gizmos.line_2d(
            reticle + Vec2::new(-16.0, 0.0),
            reticle + Vec2::new(-6.0, 0.0),
            cyan,
        );
        gizmos.line_2d(
            reticle + Vec2::new(6.0, 0.0),
            reticle + Vec2::new(16.0, 0.0),
            cyan,
        );
        gizmos.line_2d(
            reticle + Vec2::new(0.0, -16.0),
            reticle + Vec2::new(0.0, -6.0),
            cyan,
        );
        gizmos.line_2d(
            reticle + Vec2::new(0.0, 6.0),
            reticle + Vec2::new(0.0, 16.0),
            cyan,
        );
    }

    let pulse = 0.55 + 0.45 * (time.elapsed_secs() * 28.0).sin().abs();
    for (alien, pos, health, shield, telegraph, tether) in &alien_q {
        let bar_offset = match alien.alien_type {
            AlienType::Mite => 20.0,
            AlienType::Juggernaut | AlienType::HiveCarrier => 54.0,
            _ => 42.0,
        };
        draw_status_bars(&mut gizmos, pos.0, bar_offset, health, shield);
        if let Some(tele) = telegraph {
            gizmos.line_2d(pos.0, tele.target_pos, Color::srgba(3.0, 0.2, 0.2, pulse));
        }
        if let Some(tether) = tether {
            gizmos.line_2d(pos.0, tether.target_pos, Color::srgba(0.25, 2.8, 3.0, 0.85));
        }
    }

    // Faint dotted trigger-radius ring around every ProximityMine
    for (mine_pos, mine) in &mine_q {
        let armed = mine.arm_timer <= 0.0;
        let ring_color = if armed {
            Color::srgba(2.4, 0.25, 0.30, 0.38)
        } else {
            Color::srgba(1.4, 0.45, 0.25, 0.22)
        };
        let segments = 12usize;
        let step = std::f32::consts::TAU / segments as f32;
        for i in 0..segments {
            let a0 = i as f32 * step;
            let a1 = a0 + step * 0.45;
            let p0 = mine_pos.0 + Vec2::new(a0.cos(), a0.sin()) * mine.trigger_radius;
            let p1 = mine_pos.0 + Vec2::new(a1.cos(), a1.sin()) * mine.trigger_radius;
            gizmos.line_2d(p0, p1, ring_color);
        }
    }
}

fn draw_status_bars(
    gizmos: &mut Gizmos,
    origin: Vec2,
    y_offset: f32,
    health: &Health,
    shield: &Shield,
) {
    const BAR_WIDTH: f32 = 56.0;
    let half_w = BAR_WIDTH * 0.5;
    let hp_y = origin.y + y_offset;
    let sh_y = hp_y + 7.0;

    let hp_ratio = if health.max > 0.0 {
        (health.current / health.max).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let sh_ratio = if shield.max > 0.0 {
        (shield.current / shield.max).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let bg = Color::srgba(0.08, 0.08, 0.12, 0.85);
    let hp_color = Color::srgb(0.2, 1.6, 0.45);
    let sh_color = Color::srgb(0.25, 0.9, 2.2);

    gizmos.line_2d(
        Vec2::new(origin.x - half_w, hp_y),
        Vec2::new(origin.x + half_w, hp_y),
        bg,
    );
    if hp_ratio > 0.0 {
        gizmos.line_2d(
            Vec2::new(origin.x - half_w, hp_y),
            Vec2::new(origin.x - half_w + BAR_WIDTH * hp_ratio, hp_y),
            hp_color,
        );
    }

    gizmos.line_2d(
        Vec2::new(origin.x - half_w, sh_y),
        Vec2::new(origin.x + half_w, sh_y),
        bg,
    );
    if sh_ratio > 0.0 {
        gizmos.line_2d(
            Vec2::new(origin.x - half_w, sh_y),
            Vec2::new(origin.x - half_w + BAR_WIDTH * sh_ratio, sh_y),
            sh_color,
        );
    }
}

fn hdr_hex_color(hex: u32, boost: f32) -> Color {
    let r = (((hex >> 16) & 0xff) as f32 / 255.0) * boost;
    let g = (((hex >> 8) & 0xff) as f32 / 255.0) * boost;
    let b = ((hex & 0xff) as f32 / 255.0) * boost;
    Color::srgb(r, g, b)
}
