//! The hover walk's reads of widgets (`super::Walk`, split out of
//! `menu_walk.rs`; ported from truekeys, crates/controls/src/menu.rs, MIT,
//! Copyright (c) 2026 the truekeys contributors, github.com/FiveNine/truekeys
//! @ af58f67; the licence is in `super::super`): a widget's children, the
//! row under the pointer in a list, and whether the title's focusable test
//! may be asked about a widget.

use super::{R, Row, Ui, Walk, contains, inside, ptr, visible_in_clip};

impl<U: Ui> Walk<'_, U> {
    pub(super) fn children(&self, w: usize, most: u32) -> R<Option<(u32, usize)>> {
        let count = self.r32(w + self.l.widget_count)?;
        let arr = self.r64(w + self.l.widget_children)?;
        Ok(((1..=most).contains(&count) && ptr(arr)).then_some((count, arr)))
    }

    /// A selectable row: it carries a highlight child (cards nest it 2 deep; the phone's icons have their own).
    pub(super) fn has_highlight(&self, w: usize, depth: usize) -> R<bool> {
        let Some((count, arr)) = self.children(w, 64)? else {
            return Ok(false);
        };
        for i in 0..count as usize {
            let c = self.r64(arr + 8 * i)?;
            if !ptr(c) {
                continue;
            }
            let vt = self.r64(c)?;
            if vt == self.c.row_highlight
                || (depth == 0 && vt == self.c.icon_highlight)
                || (depth < 2 && self.has_highlight(c, depth + 1)?)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The list row under the point, nested lists included.
    pub(super) fn list_item(
        &mut self,
        w: usize,
        px: f32,
        py: f32,
        depth: usize,
        clip: Option<[f32; 4]>,
    ) -> R<Option<Row>> {
        if depth > 5 || !self.visible(w)? {
            return Ok(None);
        }
        let Some((count, arr)) = self.children(w, 512)? else {
            return Ok(None);
        };
        let is_list = self.ui.dyn_list(w);
        let mut best: Option<Row> = None;
        for i in 0..count as i32 {
            let c = self.r64(arr + 8 * i as usize)?;
            if !self.visible(c)? {
                continue;
            }
            if let Some(found) = self.list_item(c, px, py, depth + 1, clip)?
                && best.is_none_or(|b| found.area < b.area)
            {
                best = Some(found);
            }
            if is_list
                && self.has_highlight(c, 0)?
                && let Some(r) = self
                    .bounds(c)?
                    .filter(|r| visible_in_clip(*r, clip, px, py))
                && let Some(area) = contains(r, px, py)
                && best.is_none_or(|b| area < b.area)
            {
                let id = self.ui.item_id(w, i);
                if id != -1 {
                    best = Some(Row {
                        id,
                        area,
                        clipped: !inside(r, clip),
                        of: w,
                        index: i,
                    });
                }
            }
        }
        Ok(best)
    }

    /// The visible direct row of `w` under the point, by index (lists whose
    /// controller can't be asked), through single-child scroll containers
    /// (carousels of cards).
    pub(super) fn row_under(&mut self, mut w: usize, px: f32, py: f32) -> R<Option<Row>> {
        let clip = self.bounds(w)?;
        if !self.visible(w)? {
            return Ok(None);
        }
        for _ in 0..2 {
            if let Some((1, arr)) = self.children(w, 512)? {
                let only = self.r64(arr)?;
                if self.visible(only)? && self.r32(only + self.l.widget_count)? > 1 {
                    w = only;
                    continue;
                }
            }
            break;
        }
        let Some((count, arr)) = self.children(w, 512)? else {
            return Ok(None);
        };
        let mut best: Option<Row> = None;
        for i in 0..count as i32 {
            let c = self.r64(arr + 8 * i as usize)?;
            if !self.visible(c)? || !self.has_highlight(c, 0)? {
                continue;
            }
            if let Some(r) = self
                .bounds(c)?
                .filter(|r| visible_in_clip(*r, clip, px, py))
                && let Some(area) = contains(r, px, py)
                && best.is_none_or(|b| area < b.area)
            {
                best = Some(Row {
                    id: i,
                    area,
                    clipped: !inside(r, clip),
                    of: w,
                    index: i,
                });
            }
        }
        Ok(best)
    }

    /// Whether `is_focusable` may be called on `widget` (the widget of a
    /// node of its kind, checked by the caller): the widget is an object of
    /// the image, and the test calls the class of every entry of its
    /// component list (`{entries, u16 count}`) unchecked. The entries'
    /// classes are open-ended (any UI component), so they are held to the
    /// image.
    pub(super) fn focusable_safe(&self, widget: usize) -> R<bool> {
        if !self.obj(widget)? {
            return Ok(false);
        }
        let list = self.r64(widget + self.l.widget_components)?;
        if list == 0 {
            return Ok(true);
        }
        if !ptr(list) {
            return Ok(false);
        }
        let entries = self.r64(list)?;
        let count = usize::from(self.r16(list + 8)?);
        if count == 0 {
            return Ok(true);
        }
        if count > 64 || !ptr(entries) {
            return Ok(false);
        }
        for i in 0..count {
            let e = self.r64(entries + 8 * i)?;
            if e != 0 && !self.obj(e)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
