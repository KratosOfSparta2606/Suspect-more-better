//! With `SUSPECT_NATIVE_MESH_REST=1` no mesh pipeline stays in place behind its draws: a trial for Intel's cards, off by itself.
//!
//! An Arc B580 stopped (`DXGI_ERROR_DEVICE_HUNG`) where a mesh pipeline was still in place while copies, clears, dispatches, barriers or the end of
//! the list were recorded behind it. So a plain pipeline, a vertex program of ours that nothing is ever drawn with, takes its place before any of
//! those, and the mesh pipeline comes back before its next draw, behind that draw's barriers: the layouts', and those that have draws wait for each
//! other ([`super::super::drain`], [`super::super::spared`]). Mesh draws in a row with nothing between them keep theirs. The picture is the same. Without
//! the switch there is no plain pipeline, and every list is as it was.
//!
//! Off because of what it costs beside [`super::super::drain`], which on Intel's cards has every mesh draw wait and so leaves none of them in a row: each
//! puts both pipelines in place. On Intel's driver 76 mesh draws with the plain pipeline behind them filled the first 64 KiB of a list's memory (of
//! dispatches 264 did not; measured by OreoFR), and behind those 64 KiB a B580's driver goes wrong too. Nothing here ends a list before that.
//!
//! After OreoFR (Mandy), GPL-3.0-or-later.
use super::super::desc::Stage;
use super::*;

fn wanted(said: Option<&str>) -> bool {
    said.map(str::trim) == Some("1")
}

#[cfg(test)]
thread_local! {
    /// What the switch says on this thread (tests).
    pub(super) static TEST: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// The plain pipeline; `None` where mesh pipelines may stay, or if it cannot be made (the log says so).
pub(super) fn pipeline(device: &ID3D12Device) -> Option<ID3D12PipelineState> {
    let said = std::env::var("SUSPECT_NATIVE_MESH_REST").ok();
    let said = said.as_deref();
    #[cfg(test)]
    let said = TEST.get().or(said);
    if !wanted(said) {
        return None;
    }
    match super::super::screen::draws_nothing(device) {
        Ok(made) => {
            tracing::info!("PC renderer: no mesh pipeline stays in place behind its draws (SUSPECT_NATIVE_MESH_REST=1)");
            Some(made)
        }
        Err(why) => {
            tracing::warn!("PC renderer: mesh pipelines stay in place behind their draws: {why}");
            None
        }
    }
}

impl Recorder {
    /// Something other than a draw is recorded next, or the list ends: the plain pipeline takes the place of a mesh pipeline, if one is there.
    #[inline]
    pub(super) fn rest(&mut self) {
        if self.mesh
            && let (Some(plain), Some(open)) = (&self.r.mesh_rest, &self.open)
        {
            // SAFETY: a list that is being recorded, a pipeline that lives as long as the renderer.
            unsafe { open.list.SetPipelineState(plain) };
            (self.mesh, self.state) = (false, 0);
        }
    }

    /// Whether the pipeline of a draw is put in place right before it ([`Self::set_mesh`]), and not with its arguments.
    #[inline]
    pub(super) fn sets_later(&self, made: &Made) -> bool {
        self.r.mesh_rest.is_some() && made.plan.stages.iter().any(|s| s.stage == Stage::Mesh)
    }

    /// Right before a draw, behind everything that goes into the list for it: puts a mesh pipeline in place that must not stand in front of that.
    #[inline]
    pub(super) fn set_mesh(&mut self, list: &ID3D12GraphicsCommandList7, made: &Made) {
        if self.sets_later(made)
            && let Some(state) = made.state()
            && self.state != state.as_raw() as usize
        {
            (self.state, self.mesh) = (state.as_raw() as usize, true);
            made.set(list);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_there_only_if_asked_for() {
        assert_eq!([None, Some(""), Some("0"), Some(" 1 ")].map(wanted), [false, false, false, true]);
    }
}
