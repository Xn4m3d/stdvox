//! Where the overlay goes. Pure geometry in physical pixels, so it can be tested without a screen.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
        }
    }
}

/// Screen and edge for the overlay. It lives on the `home` screen and never follows the clicks; only a full-screen
/// program on `home` moves it, to the nearest free screen. The edge is the one where two screens meet, since the user
/// sits in front of it. `None` when every screen is taken: nothing must be drawn over a game.
pub fn place(screens: &[Rect], home: usize, taken: &[bool]) -> Option<(Rect, Side)> {
    let center = |i: usize| (screens[i].x + screens[i].w / 2, screens[i].y + screens[i].h / 2);
    let distance = |a: usize, b: usize| (center(a).0 - center(b).0).abs() + (center(a).1 - center(b).1).abs();
    let free = |i: &usize| !taken.get(*i).copied().unwrap_or(false);
    let shown = (0..screens.len())
        .filter(free)
        .min_by_key(|i| distance(*i, home.min(screens.len() - 1)))?;
    let neighbour = (0..screens.len()).filter(|i| *i != shown).min_by_key(|i| distance(*i, shown));
    let left = neighbour.is_some_and(|n| center(n).0 < center(shown).0);
    Some((screens[shown], if left { Side::Left } else { Side::Right }))
}

/// Position of something against that edge, vertically centred.
pub fn layout(screen: Rect, side: Side, size: (i32, i32), margin: i32) -> (i32, i32) {
    let x = match side {
        Side::Left => screen.x + margin,
        Side::Right => screen.x + screen.w - margin - size.0,
    };
    (x, screen.y + (screen.h - size.1) / 2)
}

impl Rect {
    pub fn contains(&self, (x, y): (i32, i32), around: i32) -> bool {
        x >= self.x - around && x < self.x + self.w + around && y >= self.y - around && y < self.y + self.h + around
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: Rect = Rect {
        x: 0,
        y: 0,
        w: 2560,
        h: 1440,
    };
    const RIGHT: Rect = Rect {
        x: 2560,
        y: 0,
        w: 2560,
        h: 1440,
    };
    const LEFT: Rect = Rect {
        x: -1920,
        y: 200,
        w: 1920,
        h: 1080,
    };

    #[test]
    fn it_stays_home_beside_the_other_screen() {
        assert_eq!(place(&[MAIN, RIGHT], 0, &[false, false]), Some((MAIN, Side::Right)));
        assert_eq!(place(&[RIGHT, MAIN], 1, &[false, false]), Some((MAIN, Side::Right)));
        assert_eq!(place(&[MAIN], 0, &[false]), Some((MAIN, Side::Right)));
    }

    #[test]
    fn a_game_on_the_right_screen_does_not_move_it() {
        assert_eq!(place(&[MAIN, RIGHT], 0, &[false, true]), Some((MAIN, Side::Right)));
    }

    #[test]
    fn a_game_on_its_screen_sends_it_across_the_seam() {
        assert_eq!(place(&[MAIN, RIGHT], 0, &[true, false]), Some((RIGHT, Side::Left)));
        assert_eq!(place(&[MAIN, RIGHT, LEFT], 0, &[true, false, false]), Some((LEFT, Side::Right)));
        assert_eq!(place(&[MAIN, RIGHT, LEFT], 0, &[true, false, true]), Some((RIGHT, Side::Left)));
    }

    #[test]
    fn without_a_free_screen_nothing_is_shown() {
        assert_eq!(place(&[MAIN], 0, &[true]), None);
        assert_eq!(place(&[MAIN, RIGHT], 0, &[true, true]), None);
        assert_eq!(place(&[], 0, &[]), None);
    }

    #[test]
    fn it_touches_its_edge_and_stays_inside_the_screen() {
        assert_eq!(layout(MAIN, Side::Right, (740, 560), 0), (1820, 440));
        assert_eq!(layout(RIGHT, Side::Left, (740, 560), 0), (2560, 440));
        assert_eq!(layout(LEFT, Side::Right, (290, 282), 12), (-302, 599));
    }
}
