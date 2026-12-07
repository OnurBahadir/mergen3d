//! Routes id readbacks (see `mergen3d_render::Picker`): clicks wait for a
//! free readback and act once their answer arrives; the newest other answer
//! says what lies under the cursor.

use std::collections::VecDeque;

use mergen3d_render::{Pick, Picked};

use crate::ui::ViewClick;

#[derive(Debug, Default)]
pub struct PickRouter {
    /// Clicks waiting for a free readback.
    clicks: VecDeque<ViewClick>,
    /// Readbacks of clicks on their way.
    click_requests: Vec<(u64, ViewClick)>,
    /// Newest readback applied as what lies under the cursor.
    hover_answered: Option<u64>,
}

/// What an answered readback means.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Routed {
    Click(ViewClick, Picked),
    Hover(Picked),
}

impl PickRouter {
    pub fn push_click(&mut self, click: ViewClick) {
        self.clicks.push_back(click);
    }

    /// Forgets waiting clicks, e.g. when another scene is shown.
    pub fn clear(&mut self) {
        self.clicks.clear();
        self.click_requests.clear();
    }

    /// Asks for the ids under waiting clicks, then under the cursor.
    /// `copy` records a readback of one pixel and returns its request
    /// number, or `None` while all readbacks are busy.
    pub fn request(
        &mut self,
        pointer: Option<[u32; 2]>,
        mut copy: impl FnMut([u32; 2]) -> Option<u64>,
    ) {
        while let Some(&click) = self.clicks.front() {
            let Some(request) = copy(click.pixel) else { return };
            self.click_requests.push((request, click));
            self.clicks.pop_front();
        }
        if let Some(pixel) = pointer {
            copy(pixel);
        }
    }

    /// What the finished readbacks (oldest first) mean. Answers about the
    /// cursor older than one already applied are dropped.
    pub fn route(&mut self, picks: impl IntoIterator<Item = Pick>) -> Vec<Routed> {
        let mut routed = Vec::new();
        for pick in picks {
            if let Some(i) = self.click_requests.iter().position(|&(r, _)| r == pick.request) {
                let (_, click) = self.click_requests.swap_remove(i);
                routed.push(Routed::Click(click, pick.picked));
            } else if self.hover_answered.is_none_or(|answered| pick.request > answered) {
                self.hover_answered = Some(pick.request);
                routed.push(Routed::Hover(pick.picked));
            }
        }
        routed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click(x: u32) -> ViewClick {
        ViewClick { pixel: [x, 0], double: false, extend: false, point: None }
    }

    fn pick(request: u64, picked: Picked) -> Pick {
        Pick { request, pixel: [0, 0], picked }
    }

    #[test]
    fn clicks_wait_for_a_free_readback() {
        let mut router = PickRouter::default();
        router.push_click(click(1));
        router.push_click(click(2));
        let mut asked = Vec::new();
        // One readback free: the first click gets it, the cursor waits.
        let mut free = 1;
        let mut next = 10;
        router.request(Some([5, 5]), |pixel| {
            (free > 0).then(|| {
                free -= 1;
                asked.push(pixel);
                next += 1;
                next
            })
        });
        assert_eq!(asked, [[1, 0]]);
        router.request(None, |pixel| {
            asked.push(pixel);
            Some(20)
        });
        assert_eq!(asked, [[1, 0], [2, 0]]);
        // Answers come back in any order and find their click.
        let routed = router.route([pick(20, Picked::Bond(3)), pick(11, Picked::Sphere(7))]);
        assert_eq!(
            routed,
            [Routed::Click(click(2), Picked::Bond(3)), Routed::Click(click(1), Picked::Sphere(7))]
        );
    }

    #[test]
    fn stale_cursor_answers_are_dropped() {
        let mut router = PickRouter::default();
        let routed = router.route([pick(4, Picked::Sphere(1)), pick(6, Picked::Nothing)]);
        assert_eq!(routed, [Routed::Hover(Picked::Sphere(1)), Routed::Hover(Picked::Nothing)]);
        assert_eq!(router.route([pick(5, Picked::Sphere(2))]), []);
        assert_eq!(router.route([pick(7, Picked::Sphere(2))]), [Routed::Hover(Picked::Sphere(2))]);
    }
}
