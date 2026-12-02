
use std::collections::{BTreeMap, HashMap};

use pumbo_protocol::types::Reader;

pub const OFFHAND_CONTAINER_SLOT: i16 = 45;
pub const OFFHAND_INVENTORY_SLOT: i32 = 40;
pub const CHEST_CONTAINER_SLOT: i16 = 6;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Item {
    pub id: i32,
    pub count: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComponentKind {
    VarInt,
    Unit,
    Bool,
    Text,
    Enchantments,
    TooltipDisplay,
}

#[derive(Clone, Debug, Default)]
pub struct ComponentIds {
    pub kinds: HashMap<i32, ComponentKind>,
    pub riptide: Option<i32>,
}

#[derive(Clone, Debug, Default)]
pub struct Inventory {
    slots: BTreeMap<i16, Item>,
    riptide: BTreeMap<i16, u8>,
    pub components: ComponentIds,
    pub selected: u8,
    pub state: i32,
}

impl Inventory {
    pub fn with_components(components: ComponentIds) -> Self {
        Self {
            components,
            ..Self::default()
        }
    }

    pub fn item(&self, container_slot: i16) -> Option<&Item> {
        self.slots.get(&container_slot)
    }

    pub fn offhand(&self) -> Option<&Item> {
        self.item(OFFHAND_CONTAINER_SLOT)
    }

    pub fn riptide(&self, container_slot: i16) -> u8 {
        self.riptide.get(&container_slot).copied().unwrap_or(0)
    }

    pub fn hotbar_slot(&self, id: i32) -> Option<u8> {
        (0..9u8).find(|&i| self.item(36 + i16::from(i)).is_some_and(|item| item.id == id))
    }

    fn put(&mut self, slot: i16, (item, riptide): (Item, u8)) {
        if riptide > 0 {
            self.riptide.insert(slot, riptide);
        } else {
            self.riptide.remove(&slot);
        }
        if item.count > 0 {
            self.slots.insert(slot, item);
        } else {
            self.slots.remove(&slot);
        }
    }

    pub fn set_slot(&mut self, payload: &[u8]) -> Result<(), &'static str> {
        let mut r = Reader::new(payload);
        let container = r.varint().map_err(|_| "malformed container id")?;
        let state = r.varint().map_err(|_| "malformed inventory state")?;
        let slot = r.i16().map_err(|_| "malformed inventory slot")?;
        let item = tail_item(&mut r, &self.components)?;
        if container == 0 {
            self.state = state;
            self.put(slot, item);
        }
        Ok(())
    }

    pub fn set_player_inventory(&mut self, payload: &[u8]) -> Result<(), &'static str> {
        let mut r = Reader::new(payload);
        let slot = r.varint().map_err(|_| "malformed player inventory slot")?;
        let item = tail_item(&mut r, &self.components)?;
        let container_slot = match slot {
            0..=8 => 36 + slot,
            9..=35 => slot,
            36..=39 => 44 - slot,
            OFFHAND_INVENTORY_SLOT => i32::from(OFFHAND_CONTAINER_SLOT),
            _ => return Ok(()),
        };
        self.put(
            i16::try_from(container_slot).map_err(|_| "invalid inventory slot")?,
            item,
        );
        Ok(())
    }

    pub fn set_content(&mut self, payload: &[u8]) -> Result<(), &'static str> {
        let mut r = Reader::new(payload);
        let container = r.varint().map_err(|_| "malformed container id")?;
        let state = r.varint().map_err(|_| "malformed inventory state")?;
        let count = r.varint().map_err(|_| "malformed inventory size")?;
        if container != 0 {
            return Ok(());
        }
        let count = usize::try_from(count).map_err(|_| "invalid inventory size")?;
        if count > 1024 {
            return Err("inventory is too large");
        }
        let mut updates = Vec::with_capacity(count);
        for slot in 0..count {
            let item = plain_item(&mut r, &self.components)?;
            updates.push((
                i16::try_from(slot).map_err(|_| "invalid inventory slot")?,
                item,
            ));
        }
        let _carried = tail_item(&mut r, &self.components)?;
        self.state = state;
        for (slot, item) in updates {
            self.put(slot, item);
        }
        Ok(())
    }
}

fn tail_item(r: &mut Reader<'_>, ids: &ComponentIds) -> Result<(Item, u8), &'static str> {
    let count = r.varint().map_err(|_| "malformed item count")?;
    if count == 0 {
        r.rest();
        return Ok((Item::default(), 0));
    }
    if count < 0 {
        return Err("negative item count");
    }
    let id = r.varint().map_err(|_| "malformed item id")?;
    let riptide = components(r, ids).unwrap_or(0);
    r.rest();
    Ok((Item { id, count }, riptide))
}

fn components(r: &mut Reader<'_>, ids: &ComponentIds) -> Result<u8, &'static str> {
    const BAD: &str = "malformed item components";
    let added = r.varint().map_err(|_| BAD)?;
    let removed = r.varint().map_err(|_| BAD)?;
    if !(0..=256).contains(&added) || !(0..=1024).contains(&removed) {
        return Err("too many item components");
    }
    let mut riptide = 0;
    for _ in 0..added {
        let kind = r.varint().map_err(|_| BAD)?;
        match ids.kinds.get(&kind) {
            Some(ComponentKind::VarInt) => {
                r.varint().map_err(|_| BAD)?;
            }
            Some(ComponentKind::Unit) => {}
            Some(ComponentKind::Bool) => {
                r.u8().map_err(|_| BAD)?;
            }
            Some(ComponentKind::Text) => {
                let rest = r.rest();
                let mut c = std::io::Cursor::new(rest);
                crate::protocol::nbt::read(&mut c).map_err(|_| BAD)?;
                let used = c.position() as usize;
                *r = Reader::new(&rest[used..]);
            }
            Some(ComponentKind::Enchantments) => {
                let n = r.varint().map_err(|_| BAD)?;
                if !(0..=256).contains(&n) {
                    return Err(BAD);
                }
                for _ in 0..n {
                    let enchantment = r.varint().map_err(|_| BAD)?;
                    let level = r.varint().map_err(|_| BAD)?;
                    if Some(enchantment) == ids.riptide {
                        riptide = level.clamp(0, 255) as u8;
                    }
                }
            }
            Some(ComponentKind::TooltipDisplay) => {
                r.u8().map_err(|_| BAD)?;
                let n = r.varint().map_err(|_| BAD)?;
                if !(0..=1024).contains(&n) {
                    return Err(BAD);
                }
                for _ in 0..n {
                    r.varint().map_err(|_| BAD)?;
                }
            }
            None => return Err("item components need a full component decoder"),
        }
    }
    for _ in 0..removed {
        r.varint().map_err(|_| BAD)?;
    }
    Ok(riptide)
}

fn plain_item(r: &mut Reader<'_>, ids: &ComponentIds) -> Result<(Item, u8), &'static str> {
    let count = r.varint().map_err(|_| "malformed item count")?;
    if count == 0 {
        return Ok((Item::default(), 0));
    }
    if count < 0 {
        return Err("negative item count");
    }
    let id = r.varint().map_err(|_| "malformed item id")?;
    let riptide = components(r, ids)?;
    Ok((Item { id, count }, riptide))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumbo_protocol::types::WriteExt;

    #[test]
    fn reads_component_rich_single_slot() {
        let mut p = Vec::new();
        p.put_varint(0);
        p.put_varint(7);
        p.extend_from_slice(&45i16.to_be_bytes());
        p.put_varint(1);
        p.put_varint(943);
        p.put_varint(2);
        p.extend_from_slice(&[0xaa, 0xbb, 0xcc]);
        let mut inv = Inventory::default();
        inv.set_slot(&p).unwrap();
        assert_eq!(inv.offhand(), Some(&Item { id: 943, count: 1 }));
        assert_eq!(inv.state, 7);
    }

    #[test]
    fn maps_direct_offhand_slot_to_container_slot() {
        let mut p = Vec::new();
        p.put_varint(40);
        p.put_varint(2);
        p.put_varint(812);
        let mut inv = Inventory::default();
        inv.set_player_inventory(&p).unwrap();
        assert_eq!(inv.offhand(), Some(&Item { id: 812, count: 2 }));
    }

    #[test]
    fn maps_direct_armor_slots_in_equipment_order() {
        let mut inv = Inventory::default();
        for (inventory_slot, container_slot, item_id) in [
            (36, 8, 1),
            (37, 7, 2),
            (38, CHEST_CONTAINER_SLOT, 3),
            (39, 5, 4),
        ] {
            let mut p = Vec::new();
            p.put_varint(inventory_slot);
            p.put_varint(1);
            p.put_varint(item_id);
            inv.set_player_inventory(&p).unwrap();
            assert_eq!(
                inv.item(container_slot),
                Some(&Item {
                    id: item_id,
                    count: 1
                })
            );
        }
    }

    #[test]
    fn mirrors_plain_full_player_inventory() {
        let mut p = Vec::new();
        p.put_varint(0);
        p.put_varint(3);
        p.put_varint(46);
        for slot in 0..46 {
            if slot == 45 {
                p.put_varint(1);
                p.put_varint(900);
                p.put_varint(0);
                p.put_varint(0);
            } else {
                p.put_varint(0);
            }
        }
        p.put_varint(0);
        let mut inv = Inventory::default();
        inv.set_content(&p).unwrap();
        assert_eq!(inv.offhand(), Some(&Item { id: 900, count: 1 }));
    }

    #[test]
    fn rejects_component_content_without_partial_update() {
        let mut p = Vec::new();
        p.put_varint(0);
        p.put_varint(4);
        p.put_varint(1);
        p.put_varint(1);
        p.put_varint(900);
        p.put_varint(1);
        let mut inv = Inventory::default();
        assert!(inv.set_content(&p).is_err());
        assert!(inv.slots.is_empty());
        assert_eq!(inv.state, 0);
    }
}
