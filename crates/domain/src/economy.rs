//! Shop catalog queries, buy/sell affordability, Scrap + Credits item upgrading,
//! and credit formatting.

use crate::config::{
    MAX_UPGRADE_TIER, UPGRADE_BASE_CREDIT_COST, UPGRADE_BASE_SCRAP_COST, UPGRADE_STAT_MULTIPLIER,
    item_catalog,
};
use crate::models::{InventoryItem, ItemStats, ItemType, ShopItem};

/// Filter category for shop listings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShopCategory {
    All,
    Lasers,
    Shields,
    Speed,
}

/// Credit and Scrap cost to upgrade an item by one tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpgradeCost {
    pub credits: u32,
    pub scrap: u32,
}

/// Returns all shop items matching `category`.
#[must_use]
pub fn get_shop_items(category: ShopCategory) -> Vec<ShopItem> {
    item_catalog()
        .into_iter()
        .filter(|item| match category {
            ShopCategory::All => true,
            ShopCategory::Lasers => item.item_type == ItemType::Laser,
            ShopCategory::Shields => item.item_type == ItemType::ShieldGenerator,
            ShopCategory::Speed => item.item_type == ItemType::SpeedGenerator,
        })
        .collect()
}

/// Returns `true` if `player_credits >= item_price`.
#[must_use]
pub const fn can_afford(player_credits: u32, item_price: u32) -> bool {
    player_credits >= item_price
}

/// Returns `true` if the player can afford `item` and does not already own it.
#[must_use]
pub fn can_purchase_item(player_credits: u32, item: &ShopItem, owned_item_ids: &[String]) -> bool {
    can_afford(player_credits, item.price) && !owned_item_ids.contains(&item.id)
}

/// Deducts `item_price` from `player_credits`, returning `None` if unaffordable.
#[must_use]
pub const fn process_purchase(player_credits: u32, item_price: u32) -> Option<u32> {
    player_credits.checked_sub(item_price)
}

/// Computes the Credit and Scrap cost to upgrade `item` to `item.tier + 1` (`25 Scrap + 5,000 Credits`).
#[must_use]
pub const fn calculate_upgrade_cost(_item: &InventoryItem) -> UpgradeCost {
    UpgradeCost {
        credits: UPGRADE_BASE_CREDIT_COST,
        scrap: UPGRADE_BASE_SCRAP_COST,
    }
}

/// Returns `true` if `item` is below [`MAX_UPGRADE_TIER`] and the player has enough credits & scrap.
#[must_use]
pub fn can_upgrade_item(item: &InventoryItem, player_credits: u32, player_scrap: u32) -> bool {
    if item.tier >= MAX_UPGRADE_TIER {
        return false;
    }
    let cost = calculate_upgrade_cost(item);
    player_credits >= cost.credits && player_scrap >= cost.scrap
}

/// Returns a new [`InventoryItem`] upgraded by one tier with +15% stat scaling,
/// or `None` if the item is already at [`MAX_UPGRADE_TIER`] (Tier 5).
#[must_use]
pub fn calculate_upgraded_item(item: &InventoryItem) -> Option<InventoryItem> {
    if item.tier >= MAX_UPGRADE_TIER {
        return None;
    }

    let mut upgraded = item.clone();
    upgraded.tier += 1;
    if let Some(dmg) = upgraded.stats.damage.as_mut() {
        *dmg *= UPGRADE_STAT_MULTIPLIER;
    }
    if let Some(shield) = upgraded.stats.shield.as_mut() {
        *shield *= UPGRADE_STAT_MULTIPLIER;
    }
    if let Some(speed) = upgraded.stats.speed_bonus.as_mut() {
        *speed *= UPGRADE_STAT_MULTIPLIER;
    }

    Some(upgraded)
}

/// Derives authoritative [`ItemStats`] for a catalog [`ShopItem`] at `tier` (`1..=MAX_UPGRADE_TIER`),
/// applying [`UPGRADE_STAT_MULTIPLIER`] identically to [`calculate_upgraded_item`].
#[must_use]
pub fn calculate_item_stats_for_tier(cat_item: &ShopItem, tier: u8) -> ItemStats {
    let mut item = InventoryItem::from(cat_item.clone());
    let clamped_tier = tier.clamp(1, MAX_UPGRADE_TIER);
    while item.tier < clamped_tier {
        if let Some(next) = calculate_upgraded_item(&item) {
            item = next;
        } else {
            break;
        }
    }
    item.stats
}

/// Formats credits into a compact HUD label (e.g. `2500` -> `"3k"`, `100000` -> `"100k"`).
#[must_use]
pub fn format_credits_short(credits: u32) -> String {
    if credits >= 1_000 {
        let rounded_k = ((credits as f64) / 1_000.0).round() as u64;
        format!("{rounded_k}k")
    } else {
        credits.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::approximately;

    #[test]
    fn shop_queries_filter_by_category() {
        assert_eq!(get_shop_items(ShopCategory::All).len(), 12);
        assert_eq!(get_shop_items(ShopCategory::Lasers).len(), 4);
        assert_eq!(get_shop_items(ShopCategory::Shields).len(), 4);
        assert_eq!(get_shop_items(ShopCategory::Speed).len(), 4);
    }

    #[test]
    fn purchase_rules_enforce_affordability_and_ownership() {
        let laser = get_shop_items(ShopCategory::Lasers).remove(0);
        assert!(can_purchase_item(10_000, &laser, &[]));
        assert!(!can_purchase_item(9_999, &laser, &[]));
        assert!(!can_purchase_item(
            50_000,
            &laser,
            std::slice::from_ref(&laser.id)
        ));

        assert_eq!(process_purchase(10_000, 10_000), Some(0));
        assert_eq!(process_purchase(9_999, 10_000), None);
    }

    #[test]
    fn upgrade_scales_stats_by_15_percent_and_caps_at_tier_5() {
        let mut item = InventoryItem::from(get_shop_items(ShopCategory::Lasers).remove(0));
        assert_eq!(item.tier, 1);

        let cost = calculate_upgrade_cost(&item);
        assert!(!can_upgrade_item(&item, cost.credits - 1, cost.scrap));
        assert!(!can_upgrade_item(&item, cost.credits, cost.scrap - 1));
        assert!(can_upgrade_item(&item, cost.credits, cost.scrap));

        let upgraded = calculate_upgraded_item(&item).unwrap();
        assert_eq!(upgraded.tier, 2);
        assert!(approximately(upgraded.stats.damage.unwrap(), 207.0, 1e-4));

        item.tier = MAX_UPGRADE_TIER;
        assert!(!can_upgrade_item(&item, u32::MAX, u32::MAX));
        assert!(calculate_upgraded_item(&item).is_none());
    }

    #[test]
    fn format_credits_short_matches_legacy_formatting() {
        assert_eq!(format_credits_short(0), "0");
        assert_eq!(format_credits_short(999), "999");
        assert_eq!(format_credits_short(1_000), "1k");
        assert_eq!(format_credits_short(2_500), "3k");
        assert_eq!(format_credits_short(100_000), "100k");
    }
}
