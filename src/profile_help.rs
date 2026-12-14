//! Profile problems belong to Settings only. They never become switches or destinations.
use super::{Action, Settings};
use crate::{
    browser::{ProfileError, ProfileIssue},
    menu,
    ui::Palette,
};
use gpui::{
    Context, FontWeight, Image, InteractiveElement, IntoElement, ParentElement, Role,
    StatefulInteractiveElement, Styled, div, img, px, rgb,
};
use std::sync::Arc;

pub(super) struct Notice {
    pub issue: ProfileIssue,
    icon: Option<Arc<Image>>,
}

impl Notice {
    pub fn list(issues: &[ProfileIssue]) -> Vec<Self> {
        issues
            .iter()
            .map(|issue| Self {
                icon: menu::browser_icon(&issue.app),
                issue: issue.clone(),
            })
            .collect()
    }

    fn denied(&self) -> bool {
        self.issue.reason == ProfileError::AccessDenied
    }

    fn render(&self, colors: Palette) -> impl IntoElement {
        let (status, detail) = match self.issue.reason {
            ProfileError::AccessDenied => ("要許可", None),
            ProfileError::Invalid => (
                "形式エラー",
                Some("プロファイル一覧の形式を確認できません。"),
            ),
            ProfileError::Unreadable => {
                ("読み取りエラー", Some("プロファイル一覧を読み込めません。"))
            }
            ProfileError::NoProfiles => ("候補なし", Some("利用できるプロファイルがありません。")),
        };
        let mut row = div().flex().items_center().gap(px(9.));
        if let Some(icon) = &self.icon {
            row = row.child(img(icon.clone()).size(px(28.)).flex_shrink_0());
        }
        row = row
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(15.))
                    .child(self.issue.browser),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(colors.error))
                    .child(status),
            );
        let mut item = div()
            .id(self.issue.browser)
            .role(Role::Group)
            .aria_label(format!(
                "{}、{}",
                self.issue.browser,
                detail.unwrap_or(status)
            ))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(row);
        if let Some(text) = detail {
            item = item.child(div().text_color(rgb(colors.sub)).child(text));
        }
        item
    }
}

impl Settings {
    pub(super) fn needs_profile_access(&self) -> bool {
        self.notices.iter().any(Notice::denied)
    }

    pub(super) fn profile_help(&self, colors: Palette, cx: &Context<Self>) -> impl IntoElement {
        let mut help = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .text_size(px(13.))
            .line_height(px(19.));
        if self.needs_profile_access() {
            let title = "プロファイルの表示に必要な設定";
            let instructions =
                "「ce-manannan」を展開して、使うブラウザを\nオンにします。戻ると自動で更新します。";
            let mut access = div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(12.))
                .bg(rgb(colors.picked))
                .child(
                    div()
                        .id("profile-permission")
                        .role(Role::Heading)
                        .aria_label(title)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(
                    div()
                        .id("profile-instructions")
                        .role(Role::Label)
                        .aria_label(instructions)
                        .child(instructions),
                )
                .child(self.button(
                    Action::ProfileAccess,
                    "「ファイルとフォルダ」を開く ↗",
                    colors,
                    cx,
                ));
            if self.access_link_failed {
                let fallback = "開けませんでした。システム設定の「プライバシーとセキュリティ」から「ファイルとフォルダ」を開いてください。";
                access = access.child(
                    div()
                        .id("profile-link-error")
                        .role(Role::Label)
                        .aria_label(fallback)
                        .text_color(rgb(colors.error))
                        .child(fallback),
                );
            }
            // Keep the keyboard action visible even if all five browsers need access.
            help = help.child(
                access.children(
                    self.notices
                        .iter()
                        .filter(|n| n.denied())
                        .map(|n| n.render(colors)),
                ),
            );
        }
        for notice in self.notices.iter().filter(|n| !n.denied()) {
            help = help.child(div().p(px(12.)).child(notice.render(colors)));
        }
        help
    }
}
