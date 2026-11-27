//! Port of `controllers/badge-controller.ts` and `components/common/UserBadge.tsx`
//! (generated from upstream's badge list).

use leptos::prelude::*;

#[derive(Clone, Copy, Debug)]
pub struct Badge {
    pub id: i64,
    pub name: &'static str,
    pub description: &'static str,
    pub icon: Option<&'static str>,
    pub color: Option<&'static str>,
    pub background: Option<&'static str>,
    pub custom_style: &'static [(&'static str, &'static str)],
}

pub const BADGES: &[Badge] = &[
    Badge { id: -1, name: "none", description: "", icon: Some("fa-frown-open"), color: Some("var(--text-color)"), background: Some("var(--sub-color)"), custom_style: &[] },
    Badge { id: 1, name: "Developer", description: "I made this", icon: Some("fa-laptop"), color: Some("white"), background: None, custom_style: &[("animation", "rgb-bg 10s linear infinite"), ("background", "linear-gradient(45deg in hsl longer hue, hsl(330, 90%, 30%) 0%, hsl(250, 90%, 30%) 100%)")] },
    Badge { id: 2, name: "Collaborator", description: "I helped make this", icon: Some("fa-code"), color: Some("white"), background: None, custom_style: &[("animation", "rgb-bg 10s linear infinite"), ("background", "linear-gradient(45deg in hsl longer hue, hsl(330, 90%, 30%) 0%, hsl(250, 90%, 30%) 100%)")] },
    Badge { id: 3, name: "Server Mod", description: "Discord server moderator", icon: Some("fa-hammer"), color: Some("white"), background: None, custom_style: &[("animation", "rgb-bg 10s linear infinite"), ("background", "linear-gradient(45deg in hsl longer hue, hsl(330, 90%, 30%) 0%, hsl(250, 90%, 30%) 100%)")] },
    Badge { id: 4, name: "OG Account", description: "First 1000 users on the site", icon: Some("fa-baby"), color: Some("var(--bg-color)"), background: Some("var(--main-color)"), custom_style: &[] },
    Badge { id: 5, name: "OG Discordian", description: "First 1000 Discord server members", icon: Some("fa-baby"), color: Some("var(--bg-color)"), background: Some("var(--main-color)"), custom_style: &[] },
    Badge { id: 6, name: "Supporter", description: "Donated money", icon: Some("fa-heart"), color: Some("var(--text-color)"), background: Some("var(--sub-color)"), custom_style: &[] },
    Badge { id: 7, name: "Sugar Daddy", description: "Donated a lot of money", icon: Some("fa-gem"), color: Some("var(--bg-color)"), background: Some("var(--main-color)"), custom_style: &[] },
    Badge { id: 8, name: "Monkey Supporter", description: "Donated more money", icon: Some("fa-heart"), color: Some("var(--bg-color)"), background: Some("var(--main-color)"), custom_style: &[] },
    Badge { id: 9, name: "White Hat", description: "Reported critical vulnerabilities on the site", icon: Some("fa-user-secret"), color: Some("var(--bg-color)"), background: Some("var(--main-color)"), custom_style: &[] },
    Badge { id: 10, name: "Bug Hunter", description: "Reported or helped track down bugs on the site", icon: Some("fa-bug"), color: Some("var(--text-color)"), background: Some("var(--sub-color)"), custom_style: &[] },
    Badge { id: 11, name: "Content Creator", description: "Verified content creator", icon: Some("fa-video"), color: Some("var(--text-color)"), background: Some("var(--sub-color)"), custom_style: &[] },
    Badge { id: 12, name: "Contributor", description: "Contributed to the site", icon: Some("fa-hands-helping"), color: Some("var(--text-color)"), background: Some("var(--sub-color)"), custom_style: &[] },
    Badge { id: 13, name: "Mythical", description: "Yes, I'm actually this fast", icon: Some("fa-rocket"), color: Some("white"), background: None, custom_style: &[("animation", "rgb-bg 10s linear infinite"), ("background", "linear-gradient(45deg in hsl longer hue, hsl(330, 90%, 30%) 0%, hsl(250, 90%, 30%) 100%)")] },
    Badge { id: 14, name: "All Year Long", description: "Reached a streak of 365 days", icon: Some("fa-fire"), color: Some("var(--bg-color)"), background: Some("var(--main-color)"), custom_style: &[] },
    Badge { id: 15, name: "Insane", description: "I typed for 69 hours straight", icon: Some("fa-bomb"), color: Some("white"), background: Some("#093d79"), custom_style: &[("animation", "gold-shimmer 10s cubic-bezier(0.5, 0, 0.5, 1) infinite"), ("background", "linear-gradient(90deg, rgb(8 31 84) 0%, rgb(18 134 158) 100%)"), ("background-size", "200% 200%")] },
    Badge { id: 16, name: "Perfection", description: "Longest test with zero mistakes - 4 hours and 1 minute", icon: Some("fa-bullseye"), color: Some("white"), background: None, custom_style: &[("animation", "gold-shimmer 10s cubic-bezier(0.5, -0.15, 0.5, 1.15) infinite"), ("background", "linear-gradient(45deg, #b8860b 0%, #daa520 25%, #ffd700 50%, #daa520 75%, #b8860b 100%)"), ("background-size", "200% 200%")] },
    Badge { id: 17, name: "Phineas", description: "Ferb, I know what we're gonna do today...", icon: Some("fa-sun"), color: Some("white"), background: None, custom_style: &[("animation", "rgb-bg 10s linear infinite"), ("background", "linear-gradient(45deg in hsl longer hue, hsl(330, 90%, 30%) 0%, hsl(250, 90%, 30%) 100%)")] },
];

/// `getById`.
pub fn get(id: u64) -> Option<Badge> {
    BADGES.iter().find(|b| b.id == id as i64).copied()
}

/// `UserBadge`'s style: background, color, then the custom style.
fn style(b: &Badge) -> String {
    let mut s = format!("background: {}; color: {};", b.background.unwrap_or("inherit"), b.color.unwrap_or("inherit"));
    for (k, v) in b.custom_style {
        s.push_str(&format!(" {k}: {v};"));
    }
    s
}

/// `UserBadge.tsx`: the badge's icon and name (the name hidden below
/// `hide_text_below`, a breakpoint key, or always shown with None), with its
/// description as a balloon.
pub fn user_badge(id: Option<u64>, extra: &str, hide_text_below: Option<&str>, balloon_pos: &str) -> Option<impl IntoView + use<>> {
    user_badge_with(id? as i64, extra, hide_text_below, Some(balloon_pos))
}

/// `UserBadge` with `iconOnly`: the fixed-width icon alone.
pub fn user_badge_icon(id: u64, balloon_pos: &str) -> Option<impl IntoView + use<>> {
    let b = get(id)?;
    Some(view! {
        <div class="rounded-[0.5em] px-[0.5em] py-[0.25em] text-em-xs whitespace-nowrap" aria-label=b.description
            data-balloon-pos=balloon_pos.to_string() style=style(&b)>
            {b.icon.map(|icon| view! { <i class=format!("{icon} fas fa-fw")></i> })}
        </div>
    })
}

/// `user_badge` for any id (-1 is "none"); without a balloon position the
/// description is hidden (`hideDescription`).
pub fn user_badge_with(id: i64, extra: &str, hide_text_below: Option<&str>, balloon_pos: Option<&str>) -> Option<impl IntoView + use<>> {
    let b = BADGES.iter().find(|b| b.id == id).copied()?;
    let hide = match hide_text_below {
        Some("xxs") => "tw-hidden xs:inline",
        Some("xs") => "tw-hidden sm:inline",
        Some("sm") => "tw-hidden md:inline",
        Some("md") => "tw-hidden lg:inline",
        Some("lg") => "tw-hidden xl:inline",
        Some("xl") => "tw-hidden 2xl:inline",
        Some(_) => "tw-hidden 3xl:inline",
        None => "",
    };
    let class = crate::account_page::cn(&["rounded-[0.5em] px-[0.5em] py-[0.25em] text-em-xs whitespace-nowrap", extra]);
    Some(view! {
        <div class=class aria-label=balloon_pos.map(|_| b.description) data-balloon-pos=balloon_pos.map(String::from) style=style(&b)>
            {b.icon.map(|icon| view! {
                <i class=format!("{icon} fas")></i>
                <span class=crate::account_page::cn(&["pl-[0.75em]", hide])>{b.name}</span>
            })}
        </div>
    })
}
