//! Thin Bevy 0.20.1 application shell for Spacegame.
//!
//! Responsible ONLY for windowing, HDR Bloom camera, procedural neon vector meshes,
//! starfield, Gizmos overlays, transient combat VFX, and mapping raw OS input into `sim::PlayerInput`.

mod meshes;
mod settings;
mod ui;

use bevy::camera::{Hdr, ScalingMode};
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::remote::{RemotePlugin, http::RemoteHttpPlugin};
use bevy::ui::Pressed;
use bevy::ui_widgets::Button as UiButton;
use bevy::window::PrimaryWindow;
use domain::config::{PLAYER_SPAWN_POSITION, laser_ammo_stats};
use domain::models::{AlienType, LaserAmmoType, WeaponArchetype};
use domain::status_effects::StatusEffectKind;
use settings::{
    AppSettings, CAMERA_VIEWPORT_HEIGHT, DisplaySettingsPlugin, bloom_for_preset, load_settings,
    present_mode_for,
};
use sim::{
    AimState, Alien, AlienHitMessage, ChainLightningMessage, EmpBurstMessage, Health, HomingRocket,
    LaserProjectile, MortarExplodedMessage, Player, PlayerDashMessage, PlayerInput, Position2D,
    RailgunFiredMessage, RocketExplodedMessage, Shield, ShieldDrainMessage, SimPlugin,
    SniperTelegraph, StatusEffects, ThornsArcMessage, WorldConfig, to_bevy_vec2,
};
use ui::{GameUiPlugin, UiState, ui_blocks_world_input};

#[derive(Resource)]
struct VectorAssets {
    player_mesh: Handle<Mesh>,
    player_core_mesh: Handle<Mesh>,
    swarmer_mesh: Handle<Mesh>,
    skirmisher_mesh: Handle<Mesh>,
    sniper_mesh: Handle<Mesh>,
    juggernaut_mesh: Handle<Mesh>,
    rocket_mesh: Handle<Mesh>,
    mortar_mesh: Handle<Mesh>,
    player_mat: Handle<ColorMaterial>,
    player_core_mat: Handle<ColorMaterial>,
    rocket_mat: Handle<ColorMaterial>,
    mortar_mat: Handle<ColorMaterial>,
}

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
            GameUiPlugin,
        ))
        .add_systems(Startup, (setup_camera, init_vector_assets, spawn_starfield))
        .add_systems(
            Update,
            (
                follow_player_camera,
                bridge_os_input,
                (
                    attach_player_visuals,
                    attach_alien_visuals,
                    attach_projectile_visuals,
                    attach_rocket_visuals,
                ),
                sync_player_orientation_and_thrusters.run_if(sim::systems::sim_is_playing),
                spawn_combat_vfx_from_messages,
                spawn_rocket_ember_trails.run_if(sim::systems::sim_is_playing),
                update_alien_tints_and_hit_flash.run_if(sim::systems::sim_is_playing),
                tick_and_draw_vfx.run_if(sim::systems::sim_is_playing),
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
        player_core_mesh: mesh_assets.add(Circle::new(5.5)),
        swarmer_mesh: mesh_assets.add(meshes::build_swarmer_mesh()),
        skirmisher_mesh: mesh_assets.add(meshes::build_skirmisher_mesh()),
        sniper_mesh: mesh_assets.add(meshes::build_sniper_mesh()),
        juggernaut_mesh: mesh_assets.add(meshes::build_juggernaut_mesh()),
        rocket_mesh: mesh_assets.add(meshes::build_rocket_mesh()),
        mortar_mesh: mesh_assets.add(Circle::new(9.0)),
        player_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.45, 2.1, 2.8))),
        player_core_mat: materials.add(ColorMaterial::from_color(Color::srgb(2.6, 3.2, 3.8))),
        rocket_mat: materials.add(ColorMaterial::from_color(Color::srgb(3.2, 1.4, 0.25))),
        mortar_mat: materials.add(ColorMaterial::from_color(Color::srgb(3.2, 1.3, 0.25))),
    });
}

fn spawn_starfield(mut commands: Commands, config: Res<WorldConfig>) {
    let mut seed: u64 = 0xDEAD_BEEF_CAFE_0020;
    let mut next_f32 = || {
        seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        let bits = ((z ^ (z >> 31)) >> 40) as u32;
        (bits as f32) / ((1u32 << 24) as f32)
    };

    for i in 0..500 {
        let x = next_f32() * config.width;
        let y = next_f32() * config.height;
        let bright = i % 7 == 0;
        let size = if bright { 3.0 } else { 1.6 };
        let color = if i % 11 == 0 {
            Color::srgba(0.85, 1.1, 1.4, if bright { 0.9 } else { 0.45 })
        } else {
            Color::srgba(1.0, 1.0, 1.0, if bright { 0.85 } else { 0.4 })
        };

        commands.spawn((
            Sprite::from_color(color, Vec2::splat(size)),
            Transform::from_xyz(x, y, -20.0),
        ));
    }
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

fn attach_player_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    player_q: Query<Entity, (With<Player>, Without<Mesh2d>)>,
) {
    for entity in &player_q {
        commands
            .entity(entity)
            .insert((
                Mesh2d(assets.player_mesh.clone()),
                MeshMaterial2d(assets.player_mat.clone()),
            ))
            .with_children(|parent| {
                parent.spawn((
                    Mesh2d(assets.player_core_mesh.clone()),
                    MeshMaterial2d(assets.player_core_mat.clone()),
                    Transform::from_xyz(-8.0, 0.0, 0.5),
                ));
            });
    }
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
        };

        let mat = materials.add(ColorMaterial::from_color(tint));
        commands
            .entity(entity)
            .insert((Mesh2d(mesh), MeshMaterial2d(mat), BaseTint(tint)));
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
    player_q: Query<&Position2D, With<Player>>,
    mut camera_q: Query<&mut Transform, With<Camera2d>>,
) {
    let (Ok(player_pos), Ok(mut cam_transform)) = (player_q.single(), camera_q.single_mut()) else {
        return;
    };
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

fn draw_world_gizmos(
    time: Res<Time>,
    mut gizmos: Gizmos,
    config: Res<WorldConfig>,
    player_q: Query<(&Position2D, &AimState, &Health, &Shield), With<Player>>,
    alien_q: Query<(&Position2D, &Health, &Shield, Option<&SniperTelegraph>), With<Alien>>,
) {
    let safe_zone = config.safe_zone_rect();
    let safe_center = to_bevy_vec2(safe_zone.center());
    gizmos.rect_2d(
        Isometry2d::from_translation(safe_center),
        Vec2::new(safe_zone.width, safe_zone.height),
        Color::srgba(0.15, 1.8, 0.85, 0.7),
    );

    if let Ok((pos, aim, health, shield)) = player_q.single() {
        draw_status_bars(&mut gizmos, pos.0, 44.0, health, shield);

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
    for (pos, health, shield, telegraph) in &alien_q {
        draw_status_bars(&mut gizmos, pos.0, 42.0, health, shield);
        if let Some(tele) = telegraph {
            gizmos.line_2d(pos.0, tele.target_pos, Color::srgba(3.0, 0.2, 0.2, pulse));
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
