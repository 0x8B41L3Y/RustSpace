//! Thin Bevy 0.20.1 application shell for Spacegame.
//!
//! Responsible ONLY for windowing, cameras, sprites, starfield, Gizmos overlays,
//! hit-flash visuals, and mapping raw OS input into `sim::PlayerInput`.

use bevy::prelude::*;
use bevy::remote::{RemotePlugin, http::RemoteHttpPlugin};
use bevy::window::PrimaryWindow;
use domain::config::{PLAYER_SPAWN_POSITION, laser_ammo_stats};
use domain::models::{AlienType, LaserAmmoType};
use sim::{
    AimState, Alien, AlienHitMessage, Health, LaserProjectile, Player, PlayerInput, Position2D,
    Shield, SimPlugin, WorldConfig, to_bevy_vec2,
};

#[derive(Resource)]
struct GameSprites {
    player: Handle<Image>,
    alien_swarmer: Handle<Image>,
    alien_skirmisher: Handle<Image>,
    alien_juggernaut: Handle<Image>,
}

#[derive(Component)]
struct BaseTint(Color);

#[derive(Component)]
struct HitFlash(f32);

fn main() {
    App::new()
        .insert_resource(ClearColor(Color::srgb(0.02, 0.03, 0.07)))
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Spacegame — Bevy 0.20".to_string(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((RemotePlugin::default(), RemoteHttpPlugin::default()))
        .add_plugins(SimPlugin)
        .add_systems(Startup, (setup_camera, load_sprites, spawn_starfield))
        .add_systems(
            Update,
            (
                bridge_os_input,
                attach_player_visuals,
                attach_alien_visuals,
                attach_projectile_visuals,
                sync_player_sprite_orientation,
                apply_alien_hit_flash,
                tick_hit_flash,
                follow_player_camera,
                draw_world_gizmos,
            ),
        )
        .run();
}

fn setup_camera(mut commands: Commands) {
    let spawn = to_bevy_vec2(PLAYER_SPAWN_POSITION);
    commands.spawn((Camera2d, Transform::from_xyz(spawn.x, spawn.y, 0.0)));
}

fn load_sprites(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(GameSprites {
        player: asset_server.load("sprites/spaceship.png"),
        alien_swarmer: asset_server.load("sprites/alien1.png"),
        alien_skirmisher: asset_server.load("sprites/alien2.png"),
        alien_juggernaut: asset_server.load("sprites/alien3.png"),
    });
}

fn spawn_starfield(mut commands: Commands, config: Res<WorldConfig>) {
    // Deterministic lightweight procedural starfield spread across the world
    let mut seed: u64 = 0xDEAD_BEEF_CAFE_0020;
    let mut next_f32 = || {
        seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        let bits = ((z ^ (z >> 31)) >> 40) as u32;
        (bits as f32) / ((1u32 << 24) as f32)
    };

    for i in 0..450 {
        let x = next_f32() * config.width;
        let y = next_f32() * config.height;
        let bright = i % 7 == 0;
        let size = if bright { 3.0 } else { 1.6 };
        let alpha = if bright { 0.85 } else { 0.45 };
        let color = if i % 11 == 0 {
            Color::srgba(0.75, 0.88, 1.0, alpha)
        } else {
            Color::srgba(1.0, 1.0, 1.0, alpha)
        };

        commands.spawn((
            Sprite::from_color(color, Vec2::splat(size)),
            Transform::from_xyz(x, y, -20.0),
        ));
    }
}

fn bridge_os_input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    camera_q: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    mut player_input: ResMut<PlayerInput>,
) {
    let up = keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp);
    let down = keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown);
    let left = keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft);
    let right = keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight);

    player_input.move_axis = Vec2::new(
        (i8::from(right) - i8::from(left)) as f32,
        (i8::from(up) - i8::from(down)) as f32,
    );
    player_input.fire_primary = mouse_buttons.pressed(MouseButton::Left);

    if keys.just_pressed(KeyCode::ShiftLeft) || keys.just_pressed(KeyCode::ShiftRight) {
        player_input.dash_pressed = true;
    }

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

    // Recompute cursor world position every frame so aiming never drifts while flying
    if let (Ok(window), Ok((camera, cam_transform))) = (window_q.single(), camera_q.single())
        && let Some(cursor_pos) = window.cursor_position()
        && let Ok(world_pos) = camera.viewport_to_world_2d(cam_transform, cursor_pos)
    {
        player_input.aim_world_pos = world_pos;
    }
}

fn attach_player_visuals(
    mut commands: Commands,
    sprites: Res<GameSprites>,
    player_q: Query<Entity, (With<Player>, Without<Sprite>)>,
) {
    for entity in &player_q {
        commands
            .entity(entity)
            .insert(Sprite::from_image(sprites.player.clone()));
    }
}

fn attach_alien_visuals(
    mut commands: Commands,
    sprites: Res<GameSprites>,
    mut alien_q: Query<(Entity, &Alien, &mut Transform), Without<Sprite>>,
) {
    for (entity, alien, mut transform) in &mut alien_q {
        let (image, scale, tint) = match alien.alien_type {
            AlienType::Swarmer => (sprites.alien_swarmer.clone(), 0.75, Color::WHITE),
            AlienType::Skirmisher => (sprites.alien_skirmisher.clone(), 1.0, Color::WHITE),
            AlienType::Sniper => (
                sprites.alien_skirmisher.clone(),
                0.9,
                Color::srgb(1.0, 0.35, 0.35),
            ),
            AlienType::Juggernaut => (sprites.alien_juggernaut.clone(), 1.25, Color::WHITE),
        };

        transform.scale = Vec3::splat(scale);
        let mut sprite = Sprite::from_image(image);
        sprite.color = tint;
        commands.entity(entity).insert((sprite, BaseTint(tint)));
    }
}

fn attach_projectile_visuals(
    mut commands: Commands,
    proj_q: Query<(Entity, &LaserProjectile), Without<Sprite>>,
) {
    for (entity, proj) in &proj_q {
        let color = if proj.owner_is_player {
            hex_to_color(laser_ammo_stats(proj.ammo_type).color)
        } else {
            Color::srgb(0.2, 1.0, 0.35)
        };
        commands
            .entity(entity)
            .insert(Sprite::from_color(color, Vec2::new(36.0, 5.0)));
    }
}

fn sync_player_sprite_orientation(
    mut player_q: Query<(&AimState, &mut Transform, &mut Sprite), With<Player>>,
) {
    if let Ok((aim, mut transform, mut sprite)) = player_q.single_mut() {
        transform.rotation = Quat::from_rotation_z(aim.angle);
        sprite.flip_y = aim.facing_left;
    }
}

fn apply_alien_hit_flash(
    mut commands: Commands,
    mut hit_messages: MessageReader<AlienHitMessage>,
    mut alien_sprites: Query<&mut Sprite, With<Alien>>,
) {
    for msg in hit_messages.read() {
        if let Ok(mut sprite) = alien_sprites.get_mut(msg.alien_entity) {
            sprite.color = Color::srgb(2.0, 2.0, 2.0);
            commands.entity(msg.alien_entity).insert(HitFlash(0.05));
        }
    }
}

fn tick_hit_flash(
    mut commands: Commands,
    time: Res<Time>,
    mut flashed_q: Query<(Entity, &mut HitFlash, &mut Sprite, Option<&BaseTint>)>,
) {
    let dt = time.delta_secs();
    for (entity, mut flash, mut sprite, base_tint) in &mut flashed_q {
        flash.0 -= dt;
        if flash.0 <= 0.0 {
            sprite.color = base_tint.map_or(Color::WHITE, |t| t.0);
            commands.entity(entity).remove::<HitFlash>();
        }
    }
}

fn follow_player_camera(
    time: Res<Time>,
    player_q: Query<&Position2D, With<Player>>,
    mut camera_q: Query<&mut Transform, With<Camera2d>>,
) {
    let (Ok(player_pos), Ok(mut cam_transform)) = (player_q.single(), camera_q.single_mut()) else {
        return;
    };
    let smoothing = 1.0 - (-10.0 * time.delta_secs()).exp();
    let current = cam_transform.translation.truncate();
    let next = current.lerp(player_pos.0, smoothing);
    cam_transform.translation.x = next.x;
    cam_transform.translation.y = next.y;
}

fn draw_world_gizmos(
    mut gizmos: Gizmos,
    config: Res<WorldConfig>,
    player_q: Query<(&Position2D, &AimState, &Health, &Shield), With<Player>>,
    alien_q: Query<(&Position2D, &Health, &Shield), With<Alien>>,
) {
    // Base Safe Zone glowing boundary rectangle
    let safe_zone = config.safe_zone_rect();
    let safe_center = to_bevy_vec2(safe_zone.center());
    gizmos.rect_2d(
        Isometry2d::from_translation(safe_center),
        Vec2::new(safe_zone.width, safe_zone.height),
        Color::srgba(0.1, 0.95, 0.55, 0.7),
    );
    gizmos.rect_2d(
        Isometry2d::from_translation(safe_center),
        Vec2::new(safe_zone.width - 10.0, safe_zone.height - 10.0),
        Color::srgba(0.1, 0.85, 1.0, 0.25),
    );

    // Player health/shield bars + cyan sci-fi crosshair & range-clamped sight line
    if let Ok((pos, aim, health, shield)) = player_q.single() {
        draw_status_bars(&mut gizmos, pos.0, 48.0, health, shield);

        // Faint range-clamped sight line
        let to_cursor = aim.target_world - pos.0;
        let clamped_dist = to_cursor.length().min(config.shooting_range);
        if clamped_dist > 10.0 {
            let sight_end = pos.0 + to_cursor.normalize_or_zero() * clamped_dist;
            gizmos.line_2d(pos.0, sight_end, Color::srgba(0.0, 0.9, 1.0, 0.18));
        }

        // Crisp cyan crosshair reticle at aim_world_pos
        let reticle = aim.target_world;
        let cyan = Color::srgb(0.0, 0.95, 1.0);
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

    // Alien world-space HP & Shield bars
    for (pos, health, shield) in &alien_q {
        draw_status_bars(&mut gizmos, pos.0, 44.0, health, shield);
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
    let hp_color = Color::srgb(0.15, 0.95, 0.35);
    let sh_color = Color::srgb(0.2, 0.55, 1.0);

    // HP bar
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

    // Shield bar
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

fn hex_to_color(hex: u32) -> Color {
    let r = ((hex >> 16) & 0xff) as f32 / 255.0;
    let g = ((hex >> 8) & 0xff) as f32 / 255.0;
    let b = (hex & 0xff) as f32 / 255.0;
    Color::srgb(r, g, b)
}
