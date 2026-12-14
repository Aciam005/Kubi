//! Minimal HUD: a centered `+` crosshair and a top-left debug text overlay.

use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;

use kubi_core::collision::player_feet_pos;
use kubi_core::coords::world_pos_to_voxel;

use crate::render::mesh_tasks::ChunkRenderState;
use crate::sandbox::{HotbarMaterials, LocalPlayer};
use crate::world::ClientVoxelWorld;

/// Marks the top-left debug text node.
#[derive(Component)]
pub struct HudText;

pub fn setup_hud(mut commands: Commands) {
    // Crosshair: a full-screen flex root centers the two overlapping bars.
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        })
        .with_children(|root| {
            root.spawn(Node {
                position_type: PositionType::Relative,
                width: Val::Px(18.0),
                height: Val::Px(18.0),
                ..default()
            })
            .with_children(|cross| {
                for bar in [
                    Node {
                        position_type: PositionType::Absolute,
                        top: Val::Px(0.0),
                        left: Val::Px(8.0),
                        width: Val::Px(2.0),
                        height: Val::Px(18.0),
                        ..default()
                    },
                    Node {
                        position_type: PositionType::Absolute,
                        top: Val::Px(8.0),
                        left: Val::Px(0.0),
                        width: Val::Px(18.0),
                        height: Val::Px(2.0),
                        ..default()
                    },
                ] {
                    cross.spawn((bar, BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.8))));
                }
            });
        });

    commands.spawn((
        HudText,
        Text::new(""),
        TextFont::from_font_size(bevy::text::FontSize::Px(15.0)),
        TextColor(Color::WHITE),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(8.0),
            left: Val::Px(8.0),
            ..default()
        },
    ));
}

/// Refreshes the HUD text every frame.
pub fn update_hud_text(
    diagnostics: Res<DiagnosticsStore>,
    hotbar: Res<HotbarMaterials>,
    world: Res<ClientVoxelWorld>,
    render_state: Res<ChunkRenderState>,
    player: Option<Single<&LocalPlayer>>,
    mut hud: Query<&mut Text, With<HudText>>,
) {
    let Ok(mut hud) = hud.single_mut() else {
        return;
    };

    let fps = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    let mut text = format!("FPS {fps:.0}\n");

    if let Some(player) = player {
        let feet = player_feet_pos(player.center);
        let voxel = world_pos_to_voxel(player.center);
        let mode = if player.fly_mode { "FLY" } else { "WALK" };
        text.push_str(&format!(
            "pos ({:.2}, {:.2}, {:.2})  feet.y {:.2}\n",
            player.center.x, player.center.y, player.center.z, feet.y
        ));
        text.push_str(&format!(
            "voxel {}  mode {mode}  grounded {}\n",
            voxel.0, player.grounded
        ));
        let idx = player.selected_idx.min(hotbar.0.len() - 1);
        let (_, name) = &hotbar.0[idx];
        text.push_str(&format!("selected [{}] {name}\n", idx + 1));
    }

    let mesh_entities: usize = render_state
        .entities
        .values()
        .map(|slots| slots.opaque.is_some() as usize + slots.translucent.is_some() as usize)
        .sum();
    text.push_str(&format!(
        "chunks {}  dirty {}  mesh entities {}",
        world.chunk_count(),
        world.dirty_count(),
        mesh_entities
    ));
    hud.0 = text;
}
