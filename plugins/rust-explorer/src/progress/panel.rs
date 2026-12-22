//! Expanded area of the existing progress window. A confirmation belongs to one
//! prompt and one selected program. Choosing another program always clears it.
use super::*;
use crate::in_use::{Choice, Lookup, Notice, Owner};
use std::rc::Rc;
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action { None, Pause, Cancel, Reply(Choice), Previous, Next, Switch, Close, Confirm, Back }

#[derive(Clone)]
enum Mode { Choose, Confirm, Checking(Rc<Lookup>), Requested, Manual }

#[derive(Clone)]
pub(super) struct Panel {
    pub notice: Notice,
    index: usize,
    mode: Mode,
}

pub(super) unsafe fn resize(hw: HWND, expanded: bool) {
    let mut r = RECT::default();
    GetWindowRect(hw, &mut r);
    let height = ui::sc(if expanded { 420 } else { 236 });
    let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if GetMonitorInfoW(MonitorFromWindow(hw, MONITOR_DEFAULTTONEAREST), &mut monitor) != 0 {
        r.top = r.top.min(monitor.rcWork.bottom - height).max(monitor.rcWork.top);
    }
    SetWindowPos(hw, ptr::null_mut(), r.left, r.top, r.right - r.left, height, SWP_NOACTIVATE | SWP_NOZORDER);
}

fn button(rc: RECT, top: i32, index: i32, count: i32) -> RECT {
    let gap = ui::sc(8);
    let width = (rc.right - ui::sc(48) - gap * (count - 1)) / count;
    let left = ui::sc(24) + index * (width + gap);
    RECT { left, top, right: left + width, bottom: top + ui::sc(32) }
}

impl Panel {
    pub fn new(notice: Notice) -> Self { Self { notice, index: 0, mode: Mode::Choose } }

    fn owners(&self) -> &[Owner] { self.notice.owners.as_deref().unwrap_or_default() }

    pub fn buttons(&self, rc: RECT) -> Vec<(Action, RECT, &'static str)> {
        let row = rc.bottom - ui::sc(54);
        let mut buttons = vec![
            (Action::Reply(Choice::Retry), button(rc, row, 0, 4), t!("Повторить", "Retry", ja: "再試行", pt: "Tentar de novo", zh: "重试", es: "Reintentar", de: "Wiederholen", fr: "Réessayer", tr: "Yeniden dene", tw: "重試", ko: "다시 시도")),
            (Action::Reply(Choice::Skip), button(rc, row, 1, 4), t!("Пропустить", "Skip", ja: "スキップ", pt: "Ignorar", zh: "跳过", es: "Omitir", de: "Überspringen", fr: "Ignorer", tr: "Atla", tw: "略過", ko: "건너뛰기")),
            (Action::Reply(Choice::SkipAll), button(rc, row, 2, 4), t!("Пропустить все", "Skip all", ja: "すべてスキップ", pt: "Ignorar tudo", zh: "全部跳过", es: "Omitir todo", de: "Alle überspr.", fr: "Tout ignorer", tr: "Tümünü atla", tw: "全部略過", ko: "모두 건너뛰기")),
            (Action::Cancel, button(rc, row, 3, 4), t!("Отмена", "Cancel", ja: "キャンセル", pt: "Cancelar", zh: "取消", es: "Cancelar", de: "Abbrechen", fr: "Annuler", tr: "İptal", tw: "取消", ko: "취소")),
        ];
        let Some(owner) = self.owners().get(self.index) else { return buttons };
        if self.owners().len() > 1 {
            for (action, offset, label) in [(Action::Previous, 64, "‹"), (Action::Next, 24, "›")] {
                let right = rc.right - ui::sc(offset);
                buttons.push((action, RECT { left: right - ui::sc(32), right, top: ui::sc(178), bottom: ui::sc(210) }, label));
            }
        }
        let action = |index| button(rc, row - ui::sc(44), index, 3);
        if owner.has_window() {
            buttons.push((Action::Switch, action(0), t!("Перейти к окну", "Switch to app", ja: "アプリに切替", pt: "Ir para o app", zh: "切换到程序", es: "Ir a la aplicación", de: "Zur App", fr: "Voir l’application", tr: "Uygulamaya geç", tw: "切換到程式", ko: "앱으로 전환")));
        }
        if matches!(self.mode, Mode::Confirm) {
            // A double click on Close lands on Back, never on Confirm.
            buttons.push((Action::Confirm, action(1), t!("Закрыть", "Confirm close", ja: "閉じる", pt: "Confirmar", zh: "确认关闭", es: "Confirmar cierre", de: "Schließen", fr: "Confirmer", tr: "Kapatmayı onayla", tw: "確認關閉", ko: "닫기 확인")));
            buttons.push((Action::Back, action(2), t!("Назад", "Back", ja: "戻る", pt: "Voltar", zh: "返回", es: "Volver", de: "Zurück", fr: "Retour", tr: "Geri", tw: "返回", ko: "뒤로")));
        } else if matches!(self.mode, Mode::Choose) && owner.can_close {
            buttons.push((Action::Close, action(2), t!("Закрыть приложение", "Close app", ja: "アプリを閉じる", pt: "Fechar app", zh: "关闭占用程序", es: "Cerrar aplicación", de: "App schließen", fr: "Fermer l’application", tr: "Uygulamayı kapat", tw: "關閉佔用程式", ko: "앱 닫기")));
        }
        buttons
    }

    pub unsafe fn paint(&self, dc: HDC, rc: RECT, hot: Action) {
        let p = ui::pal();
        let pad = ui::sc(24);
        let line = |y, right, s: &str, color| {
            ui::text(dc, s, RECT { left: pad, top: ui::sc(y), right, bottom: ui::sc(y + 22) }, color, DT_LEFT);
        };
        let right = rc.right - pad;
        ui::fill(dc, RECT { left: pad, top: ui::sc(146), right, bottom: ui::sc(147) }, winrust_common::style::mix(p.bg, p.text, 0.15), 0);
        let path = &self.notice.path;
        line(154, right, &path.file_name().unwrap_or(path.as_os_str()).to_string_lossy(), p.text);
        if let Some(owner) = self.owners().get(self.index) {
            let count = self.owners().len();
            let pos = if count > 1 { format!("{}/{}   ", self.index + 1, count) } else { String::new() };
            let label = format!("{pos}{}  (PID {})", owner.name, owner.id.pid);
            line(182, if count > 1 { right - ui::sc(80) } else { right }, &label, p.text);
            match self.mode {
                Mode::Confirm => {
                    line(212, right, t!("Можно потерять несохранённые данные.", "Closing this app may lose unsaved changes.", zh: "关闭此程序可能会丢失未保存的内容。", tw: "關閉此程式可能會遺失尚未儲存的內容。"), p.accent);
                    line(235, right, t!("Лучше перейти в приложение, сохранить и закрыть его.", "Switch to the app first, save your work and close it yourself.", zh: "建议先切换到程序，保存内容后自行关闭。", tw: "建議先切換到程式，儲存內容後自行關閉。"), p.text);
                }
                Mode::Checking(_) => {
                    line(217, right, t!("Проверка приложения…", "Checking that this app still uses the file…", zh: "正在核对程序是否仍占用此文件…", tw: "正在核對程式是否仍佔用此檔案…"), p.dim);
                }
                Mode::Requested => {
                    line(217, right, t!("Запрос отправлен. После закрытия нажмите «Повторить».", "Close requested. Once the app closes, choose Retry.", zh: "已请求关闭。请处理程序的保存提示，关闭后点「重试」。", tw: "已請求關閉。請處理儲存提示，關閉後點「重試」。"), p.dim);
                }
                Mode::Choose if owner.can_close => {}
                _ => {
                    line(217, right, t!("Закрыть не удалось. Перейдите в приложение и закройте его.", "Cannot close this app here. Switch to it and close it manually.", zh: "无法在这里关闭此程序。请切换到程序后手动关闭。", tw: "無法在這裡關閉此程式。請切換到程式後手動關閉。"), p.dim);
                }
            }
        } else {
            let message = if self.notice.owners.is_some() {
                t!("Приложение не определено.", "Could not identify the app using this file.", zh: "未识别到具体占用程序。", tw: "未識別出佔用程式。")
            } else {
                t!("Поиск приложений…", "Looking for apps using this file…", zh: "正在查找占用程序…", tw: "正在尋找佔用程式…")
            };
            line(182, right, message, p.dim);
        }
        for (action, rect, label) in self.buttons(rc) {
            draw_button(dc, rect, label, action == Action::Reply(Choice::Retry), hot == action);
        }
    }

    pub fn back(&mut self) -> bool {
        if !matches!(self.mode, Mode::Confirm | Mode::Checking(_)) { return false; }
        self.mode = Mode::Choose;
        true
    }

    // Recheck the lock after consent. Leaving this panel drops the lookup and
    // its result, so a late response cannot close an app after Cancel or Skip.
    pub fn poll_close(&mut self) -> bool {
        let Mode::Checking(lookup) = &self.mode else { return false };
        let Some(owners) = lookup.poll() else { return false };
        let selected = &self.owners()[self.index];
        self.mode = if owners.iter().any(|o| o.id == selected.id && o.can_close) && selected.request_close() {
            Mode::Requested
        } else {
            Mode::Manual
        };
        true
    }

    pub fn click(&mut self, action: Action) {
        if let Action::Reply(choice) = action { return jobs::answer(self.notice.id, choice); }
        let Some(owner) = self.owners().get(self.index) else { return };
        self.mode = match action {
            Action::Previous | Action::Next => {
                let count = self.owners().len();
                self.index = (self.index + if action == Action::Next { 1 } else { count - 1 }) % count;
                Mode::Choose
            }
            Action::Close if owner.can_close => Mode::Confirm,
            Action::Confirm if matches!(self.mode, Mode::Confirm) => {
                Mode::Checking(Rc::new(Lookup::start(&self.notice.path)))
            }
            Action::Switch if !owner.switch_to() => Mode::Manual,
            _ => Mode::Choose,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_requires_a_distinct_click_and_confirmation_follows_the_selection() {
        let mut panel = Panel::new(Notice { id: 1, path: "a.txt".into(), owners: Some(vec![Owner::sample(), Owner::sample()]) });
        let rc = RECT { right: 484, bottom: 381, ..Default::default() };
        let rect = |p: &Panel, a| p.buttons(rc).into_iter().find(|b| b.0 == a).map(|b| b.1);
        assert!(rect(&panel, Action::Confirm).is_none());
        let close = rect(&panel, Action::Close).unwrap();
        panel.click(Action::Close);
        assert!(rect(&panel, Action::Switch).is_some());
        assert!(rect(&panel, Action::Confirm).unwrap().right < close.left);
        assert_eq!(rect(&panel, Action::Back).unwrap().left, close.left);
        panel.click(Action::Next);
        assert_eq!(panel.index, 1);
        assert!(rect(&panel, Action::Confirm).is_none());
        panel.click(Action::Close);
        assert!(panel.back());
        assert!(rect(&panel, Action::Confirm).is_none());
    }
}
