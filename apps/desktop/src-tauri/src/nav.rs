//! Kết quả thật của mỗi lượt tải trang. Trợ lý chỉ được nói "Đã mở" khi một lượt
//! tải MỚI kết thúc tốt; địa chỉ hay `loading == false` không chứng minh được điều đó.
use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NavPhase {
    Started,
    /// Trang đã bắt đầu hiện nội dung nhưng chưa tải xong.
    Shown,
    #[default]
    Done,
    Failed,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Nav {
    /// Tăng mỗi lượt tải.
    pub seq: u64,
    pub phase: NavPhase,
    /// 0: không có phản hồi HTTP.
    pub http: i32,
    /// "" | "load_failed" | "aborted" | "blocked_url"
    pub error: &'static str,
    /// `NavigationId` của WebView2; `None` khi chưa được cấp.
    #[serde(skip)]
    id: Option<u64>,
    /// Lượt ngay trước, có thể còn kết thúc muộn.
    #[serde(skip)]
    old: Option<u64>,
}

impl Nav {
    /// Ứng dụng vừa yêu cầu tải; WebView2 chưa cấp số.
    pub fn request(&mut self) {
        *self = Nav {
            seq: self.seq + 1,
            phase: NavPhase::Started,
            old: self.id.or(self.old),
            ..Nav::default()
        };
    }

    pub fn starting(&mut self, id: u64) {
        if self.id == Some(id) {
            return; // chuyển hướng: vẫn là một lượt
        }
        if self.phase != NavPhase::Started || self.id.is_some() {
            self.request(); // người dùng hoặc trang tự chuyển
        }
        self.id = Some(id);
    }

    fn is_current(&self, id: u64) -> bool {
        self.id == Some(id) || (self.id.is_none() && self.old != Some(id))
    }

    pub fn shown(&mut self, id: u64) {
        if self.is_current(id) && self.phase == NavPhase::Started {
            self.id = Some(id);
            self.phase = NavPhase::Shown;
        }
    }

    pub fn completed(&mut self, id: u64, success: bool, aborted: bool, http: i32) {
        let visible = self.phase == NavPhase::Shown;
        if !self.is_current(id) || !(visible || self.phase == NavPhase::Started) {
            return;
        }
        self.id = Some(id);
        self.http = http;
        // Trang gọi `window.stop()` sau khi đã hiện thì vẫn là mở được.
        if success || (http > 0 && !aborted) || (aborted && visible) {
            self.phase = NavPhase::Done;
        } else {
            self.fail(if aborted { "aborted" } else { "load_failed" });
        }
    }

    pub fn fail(&mut self, error: &'static str) {
        self.phase = NavPhase::Failed;
        self.error = error;
    }

    /// Xong mà không cần tải: về trang chủ.
    pub fn finish(&mut self) {
        self.request();
        self.phase = NavPhase::Done;
    }

    /// Đổi `#mục` trong cùng trang không sinh ra lượt tải nào.
    pub fn same_document(&mut self) {
        if self.phase == NavPhase::Started && self.id.is_none() {
            self.phase = NavPhase::Done;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use NavPhase::*;

    fn loading(old: u64) -> Nav {
        let mut nav = Nav::default();
        nav.request();
        nav.starting(old);
        nav
    }

    #[test]
    fn one_load() {
        let mut nav = loading(7);
        nav.starting(7); // chuyển hướng
        assert_eq!((nav.seq, nav.phase), (1, Started));
        nav.shown(7);
        nav.completed(7, true, false, 200);
        assert_eq!((nav.seq, nav.phase, nav.http), (1, Done, 200));
        nav.starting(8); // người dùng bấm một liên kết
        assert_eq!((nav.seq, nav.phase, nav.http), (2, Started, 0));
    }

    #[test]
    fn a_late_end_of_the_previous_load_is_ignored() {
        let mut nav = loading(1);
        nav.request();
        nav.completed(1, true, false, 200);
        assert_eq!((nav.seq, nav.phase), (2, Started));
        nav.starting(2);
        nav.completed(1, false, true, 0);
        assert_eq!(nav.phase, Started);
        nav.completed(2, true, false, 200);
        assert_eq!(nav.phase, Done);
    }

    #[test]
    fn a_new_tab_may_miss_the_start() {
        let mut nav = Nav::default();
        nav.request();
        nav.completed(3, true, false, 200);
        assert_eq!((nav.seq, nav.phase), (1, Done));
    }

    #[test]
    fn failures_and_stops() {
        let mut nav = loading(1);
        nav.completed(1, false, false, 0);
        assert_eq!((nav.phase, nav.error), (Failed, "load_failed"));
        let mut nav = loading(1);
        nav.completed(1, false, true, 0);
        assert_eq!((nav.phase, nav.error), (Failed, "aborted"));
        let mut nav = loading(1);
        nav.shown(1);
        nav.completed(1, false, true, 0);
        assert_eq!(nav.phase, Done);
        let mut nav = loading(1);
        nav.completed(1, false, false, 404);
        assert_eq!((nav.phase, nav.http), (Done, 404));
    }

    #[test]
    fn home_and_anchors_finish_without_a_load() {
        let mut nav = Nav::default();
        nav.finish();
        assert_eq!((nav.seq, nav.phase), (1, Done));
        nav.request();
        nav.same_document();
        assert_eq!((nav.seq, nav.phase), (2, Done));
    }
}
