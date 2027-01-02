use super::*;
use crate::cli_install::{self, Plan};

#[derive(Default)]
pub(super) struct Panel {
    plan: Option<Plan>,
    confirm_remove: Option<bool>,
    message: String,
}

impl Panel {
    pub(super) fn inspect() -> Self {
        match cli_install::inspect() {
            Ok(plan) => Self {
                plan: Some(plan),
                ..Self::default()
            },
            Err(e) => Self {
                message: format!("設定を確認できません。{e:#}"),
                ..Self::default()
            },
        }
    }

    pub(super) fn view(&self, cx: &mut Context<Dashboard>) -> Div {
        let mut view = stack().child(title("ターミナル（標準の zsh）"));
        if !self.message.is_empty() {
            view = view.child(self.message.clone());
        }
        let mut actions = line();
        if let Some(p) = &self.plan {
            if let Some(remove) = self.confirm_remove {
                let explanation = if remove {
                    format!(
                        "このアプリが作成した ~/{} を削除します。新しいターミナルから PATH の追加が解除されます。",
                        p.name
                    )
                } else {
                    let verb = if p.managed() {
                        "置き換え"
                    } else {
                        "新規作成"
                    };
                    format!(
                        "~/{} を{verb}し、ログイン時に PATH の末尾に次の場所を追加します。\n{}",
                        p.name, p.directory
                    )
                };
                return view.child(explanation).child(
                    line()
                        .child(button("変更をやめる", cx, |s, _| {
                            s.state.terminal = Self::inspect();
                            Ok(())
                        }))
                        .child(button(
                            if remove {
                                "設定を削除"
                            } else {
                                "PATH に追加する"
                            },
                            cx,
                            move |s, _| {
                                let panel = &mut s.state.terminal;
                                if panel.confirm_remove.take() != Some(remove) {
                                    return Ok(());
                                }
                                let Some(plan) = panel.plan.take() else {
                                    return Ok(());
                                };
                                let result = plan.apply(remove);
                                *panel = Self::inspect();
                                if let Err(e) = result {
                                    panel.message = format!("変更結果を確認してください。{e:#}");
                                } else if remove {
                                    panel.message = "CLI の設定を解除しました。".into();
                                }
                                Ok(())
                            },
                        )),
                );
            }
            if let Some(problem) = &p.problem {
                view = view.child(format!("利用を確認できません。{problem}"));
            } else if p.configured() {
                view = view
                    .child(format!("~/{} に PATH を設定済み", p.name))
                    .child(muted(
                        "新しいターミナルで alloc-tilt --help を実行してください。",
                    ));
                if p.custom {
                    view = view.child(muted("既存の起動設定は実行していません。type -a alloc-tilt で参照先を確認してください。"));
                }
            } else {
                let (status, label) = if p.managed() {
                    ("アプリの場所が変わりました。", "CLI を修復")
                } else {
                    (
                        "アプリの CLI を alloc-tilt コマンドで使えます。",
                        "CLI をインストール",
                    )
                };
                view = view.child(muted(status));
                actions = actions.child(button(label, cx, |s, _| {
                    s.state.terminal.confirm_remove = Some(false);
                    Ok(())
                }));
            }
            if p.managed() {
                actions = actions.child(button("CLI の設定を解除", cx, |s, _| {
                    s.state.terminal.confirm_remove = Some(true);
                    Ok(())
                }));
            }
        }
        view.child(actions.child(button("状態を再確認", cx, |s, _| {
            s.state.terminal = Self::inspect();
            Ok(())
        })))
    }
}
