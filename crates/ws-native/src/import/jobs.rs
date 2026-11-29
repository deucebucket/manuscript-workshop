//! The jobs strip: a merged view of `ws_import::jobs()` and what a change means for the library.
use std::collections::HashSet;
use std::time::{Duration, Instant};
use ws_import::{JobId, JobState, JobStatus};

/// How often the job registry is read while something runs.
pub const POLL_EVERY: Duration = Duration::from_millis(300);

/// What a refresh of the job list means for the manuscript list and the open page list.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// A manuscript may have been created or finished: reload the list.
    pub library: bool,
    /// Manuscripts that gained pages (or finished): reload their page lists.
    pub pages_of: Vec<String>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        !self.library && self.pages_of.is_empty()
    }
}

#[derive(Default)]
pub struct JobBoard {
    jobs: Vec<JobStatus>,
    dismissed: HashSet<JobId>,
    last_poll: Option<Instant>,
}

impl JobBoard {
    /// Take a new snapshot of the registry and report what changed since the last one.
    pub fn merge(&mut self, new: Vec<JobStatus>) -> Changes {
        let mut ch = Changes::default();
        for n in &new {
            let prev = self.jobs.iter().find(|p| p.id == n.id);
            let (lib, pages) = match prev {
                None => (true, true),
                Some(p) => (p.state != n.state || p.phase != n.phase, p.done != n.done || p.state != n.state),
            };
            ch.library |= lib;
            if pages && !ch.pages_of.contains(&n.slug) {
                ch.pages_of.push(n.slug.clone());
            }
        }
        self.jobs = new;
        let live: HashSet<JobId> = self.jobs.iter().map(|j| j.id).collect();
        self.dismissed.retain(|id| live.contains(id));
        ch
    }

    /// Read the registry if it is time to (and always when `force`).
    pub fn poll(&mut self, force: bool) -> Changes {
        let due = force || self.last_poll.is_none_or(|t| t.elapsed() >= POLL_EVERY);
        if !due {
            return Changes::default();
        }
        self.last_poll = Some(Instant::now());
        self.merge(ws_import::jobs())
    }

    /// Jobs to show: everything not dismissed, newest first.
    pub fn visible(&self) -> Vec<&JobStatus> {
        let mut v: Vec<&JobStatus> = self.jobs.iter().filter(|j| !self.dismissed.contains(&j.id)).collect();
        v.reverse();
        v
    }

    pub fn dismiss(&mut self, id: JobId) {
        if self.jobs.iter().any(|j| j.id == id && j.state.is_finished()) {
            self.dismissed.insert(id);
        }
    }

    pub fn dismiss_finished(&mut self) {
        let ids: Vec<JobId> = self.jobs.iter().filter(|j| j.state.is_finished()).map(|j| j.id).collect();
        self.dismissed.extend(ids);
    }

    pub fn any_active(&self) -> bool {
        self.jobs.iter().any(|j| !j.state.is_finished())
    }

    pub fn any_finished_visible(&self) -> bool {
        self.visible().iter().any(|j| j.state.is_finished())
    }

    pub fn get(&self, id: JobId) -> Option<&JobStatus> {
        self.jobs.iter().find(|j| j.id == id)
    }

    pub fn is_empty(&self) -> bool {
        self.visible().is_empty()
    }
}

/// Progress as a fraction in 0..=1.
pub fn fraction(j: &JobStatus) -> f32 {
    match j.state {
        JobState::Done => 1.0,
        _ if j.total == 0 => 0.0,
        _ => (j.done as f32 / j.total as f32).clamp(0.0, 1.0),
    }
}

/// One line of text for a job's progress bar.
pub fn describe(j: &JobStatus) -> String {
    match j.state {
        JobState::Queued => "waiting".to_string(),
        JobState::Running => format!("{} {}/{}", j.phase, j.done, j.total),
        JobState::Done if j.failed_pages.is_empty() => format!("done, {} pages", j.done.max(j.total)),
        JobState::Done => format!("done, {} page(s) failed", j.failed_pages.len()),
        JobState::Failed => "failed".to_string(),
        JobState::Cancelled => "cancelled".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(id: u64, slug: &str, state: JobState, phase: &str, done: u64, total: u64) -> JobStatus {
        JobStatus {
            id: JobId(id),
            slug: slug.into(),
            title: slug.into(),
            state,
            phase: phase.into(),
            done,
            total,
            error: None,
            failed_pages: vec![],
            warnings: vec![],
            started_ms: 0,
            finished_ms: None,
        }
    }

    #[test]
    fn a_new_job_reloads_the_library() {
        let mut b = JobBoard::default();
        let c = b.merge(vec![job(1, "a", JobState::Queued, "queued", 0, 10)]);
        assert!(c.library);
        assert_eq!(c.pages_of, vec!["a".to_string()]);
    }

    #[test]
    fn arriving_pages_reload_only_that_manuscript() {
        let mut b = JobBoard::default();
        b.merge(vec![job(1, "a", JobState::Running, "pages", 1, 10), job(2, "b", JobState::Running, "pages", 1, 10)]);
        let c = b.merge(vec![job(1, "a", JobState::Running, "pages", 4, 10), job(2, "b", JobState::Running, "pages", 1, 10)]);
        assert!(!c.library, "no manuscript was created or finished");
        assert_eq!(c.pages_of, vec!["a".to_string()]);
        assert!(b.merge(vec![job(1, "a", JobState::Running, "pages", 4, 10), job(2, "b", JobState::Running, "pages", 1, 10)]).is_empty());
    }

    #[test]
    fn phase_and_state_changes_reload_the_library() {
        let mut b = JobBoard::default();
        b.merge(vec![job(1, "a", JobState::Running, "pages", 10, 10)]);
        assert!(b.merge(vec![job(1, "a", JobState::Running, "tiles", 0, 10)]).library);
        let c = b.merge(vec![job(1, "a", JobState::Done, "done", 10, 10)]);
        assert!(c.library && c.pages_of == vec!["a".to_string()]);
    }

    #[test]
    fn finished_jobs_can_be_dismissed_but_running_ones_cannot() {
        let mut b = JobBoard::default();
        b.merge(vec![job(1, "a", JobState::Running, "pages", 1, 10), job(2, "b", JobState::Done, "done", 5, 5)]);
        b.dismiss(JobId(1));
        assert_eq!(b.visible().len(), 2);
        b.dismiss(JobId(2));
        assert_eq!(b.visible().len(), 1);
        assert!(b.any_active());
        b.merge(vec![job(1, "a", JobState::Cancelled, "pages", 2, 10)]);
        b.dismiss_finished();
        assert!(b.is_empty() && !b.any_active());
    }

    #[test]
    fn newest_job_is_listed_first() {
        let mut b = JobBoard::default();
        b.merge(vec![job(1, "a", JobState::Running, "pages", 1, 2), job(2, "b", JobState::Queued, "queued", 0, 2)]);
        let ids: Vec<u64> = b.visible().iter().map(|j| j.id.0).collect();
        assert_eq!(ids, vec![2, 1]);
    }

    #[test]
    fn fractions_and_text() {
        assert_eq!(fraction(&job(1, "a", JobState::Running, "pages", 5, 10)), 0.5);
        assert_eq!(fraction(&job(1, "a", JobState::Running, "pages", 0, 0)), 0.0);
        assert_eq!(fraction(&job(1, "a", JobState::Done, "done", 0, 0)), 1.0);
        assert_eq!(describe(&job(1, "a", JobState::Running, "tiles", 3, 9)), "tiles 3/9");
        let mut j = job(1, "a", JobState::Done, "done", 9, 9);
        j.failed_pages = vec![("p1".into(), "x".into())];
        assert_eq!(describe(&j), "done, 1 page(s) failed");
    }
}
