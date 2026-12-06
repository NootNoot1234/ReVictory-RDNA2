//! Bounded timestamp pairs on ordinary host lists. No waits, extra submits,
//! fence polling, or reads of in-flight memory. Read only at reset_for_pool,
//! whose caller already observed GPU completion; other resets discard samples.
use std::sync::{Mutex, OnceLock};
use windows::Win32::Graphics::Direct3D12::*;
use super::{Host, HostList, host};
use crate::perf::Gpu;
const PAIRS: usize = 128;
struct Made { heap: ID3D12QueryHeap, back: ID3D12Resource, frequency: u64 }
#[derive(Default)]
pub(super) struct Noted {
    made: OnceLock<Option<Made>>,
    marks: Mutex<Vec<Gpu>>,
    resolved: std::sync::atomic::AtomicBool,
    open: std::sync::atomic::AtomicBool,
    counts: [std::sync::atomic::AtomicU32; 4],
}
impl Noted {
    fn made(&self) -> Option<&Made> {
        if let Some(made) = self.made.get() { return made.as_ref(); }
        self.made_on(host()?)
    }
    fn made_on(&self, h: &Host) -> Option<&Made> {
        self.made.get_or_init(|| {
            let mut heap: Option<ID3D12QueryHeap> = None;
            // SAFETY: object creation, timestamp queries on the host direct queue.
            unsafe { h.device.CreateQueryHeap(&D3D12_QUERY_HEAP_DESC {
                Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: (2 * PAIRS + 2) as u32, NodeMask: 0,
            }, &mut heap).ok()?; }
            let back = h.read_back_buffer((16 * (PAIRS + 1)) as u64)?;
            // SAFETY: a live host queue; frequency applies to these direct lists.
            let frequency = unsafe { h.queue.GetTimestampFrequency() }.ok()?;
            (frequency != 0).then_some(Made { heap: heap?, back, frequency })
        }).as_ref()
    }
}
pub(crate) struct Span<'a> { list: &'a HostList, at: Option<u32> }
impl Drop for Span<'_> {
    fn drop(&mut self) {
        if let Some(at) = self.at
            && let Some(Some(made)) = self.list.perf.made.get()
        {
            // SAFETY: same open list/query heap as the begin marker.
            unsafe { self.list.list.EndQuery(&made.heap, D3D12_QUERY_TYPE_TIMESTAMP, at + 1); }
        }
    }
}
impl HostList {
    /// Separate pair outside the per-pass sample budget: covers all commands
    /// on this host list, including indirect clamps and helper/copy passes.
    pub(super) fn perf_open(&self, h: &Host) {
        if !crate::perf::enabled() { return; }
        let Some(made) = self.perf.made_on(h) else { crate::perf::dropped(); return; };
        // SAFETY: newly opened/reset direct list; reserved pair is not reused
        // until this recording's fence completed (or it was abandoned).
        unsafe { self.list.EndQuery(&made.heap, D3D12_QUERY_TYPE_TIMESTAMP, (2 * PAIRS) as u32); }
        self.perf.open.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    pub(crate) fn perf_scope(&self, kind: Gpu) -> Span<'_> {
        let at = (|| {
            if !crate::perf::enabled() { return None; }
            let budget = [48, 48, 16, 16][kind as usize];
            if self.perf.counts[kind as usize].load(std::sync::atomic::Ordering::Relaxed) >= budget {
                crate::perf::dropped();
                return None;
            }
            let Some(made) = self.perf.made() else { crate::perf::dropped(); return None; };
            let Ok(mut marks) = self.perf.marks.try_lock() else { crate::perf::dropped(); return None; };
            if marks.len() >= PAIRS { crate::perf::dropped(); return None; }
            let at = (marks.len() * 2) as u32;
            marks.push(kind);
            self.perf.counts[kind as usize].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            // SAFETY: open host direct list; disjoint query indices per scope.
            unsafe { self.list.EndQuery(&made.heap, D3D12_QUERY_TYPE_TIMESTAMP, at); }
            Some(at)
        })();
        Span { list: self, at }
    }
    pub(super) fn perf_close(&self) {
        let Some(Some(made)) = self.perf.made.get() else { return; };
        let Ok(marks) = self.perf.marks.try_lock() else { return; };
        let total = self.perf.open.load(std::sync::atomic::Ordering::Relaxed);
        if marks.is_empty() && !total { return; }
        // SAFETY: all scopes ended before closing this list. Only initialized
        // query indices are resolved, with a disjoint reserved total pair.
        unsafe {
            if total {
                self.list.EndQuery(&made.heap, D3D12_QUERY_TYPE_TIMESTAMP, (2 * PAIRS + 1) as u32);
                self.list.ResolveQueryData(&made.heap, D3D12_QUERY_TYPE_TIMESTAMP,
                    (2 * PAIRS) as u32, 2, &made.back, (PAIRS * 16) as u64);
            }
            if !marks.is_empty() {
                self.list.ResolveQueryData(&made.heap, D3D12_QUERY_TYPE_TIMESTAMP,
                    0, (marks.len() * 2) as u32, &made.back, 0);
            }
        }
        self.perf.resolved.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    /// Only called after the existing submission fence completed.
    pub(super) fn perf_completed(&self) -> usize {
        let Some(Some(made)) = self.perf.made.get() else { return 0; };
        let Ok(mut marks) = self.perf.marks.try_lock() else { return 0; };
        if !self.perf.resolved.swap(false, std::sync::atomic::Ordering::Relaxed) {
            marks.clear();
            return 0;
        }
        let mut data = std::ptr::null_mut();
        let total = self.perf.open.load(std::sync::atomic::Ordering::Relaxed);
        let range = D3D12_RANGE { Begin: 0, End: if total { (PAIRS + 1) * 16 } else { marks.len() * 16 } };
        let mut read = 0;
        // SAFETY: reset_for_pool runs after GPU completion, never concurrently
        // with recording/submission. The range has two u64s per recorded scope.
        unsafe {
            if made.back.Map(0, Some(&range), Some(&mut data)).is_err() {
                marks.clear();
                crate::perf::dropped();
                return 0;
            }
            let words = std::slice::from_raw_parts(data.cast::<u64>(), marks.len() * 2);
            for (&kind, pair) in marks.iter().zip(words.chunks_exact(2)) {
                if let Some(ticks) = pair[1].checked_sub(pair[0]) {
                    crate::perf::gpu(kind, ticks, made.frequency);
                    read += 1;
                } else { crate::perf::dropped(); }
            }
            if total {
                let pair = data.cast::<u64>().add(2 * PAIRS);
                if let Some(ticks) = pair.add(1).read().checked_sub(pair.read()) {
                    crate::perf::gpu_list(ticks, made.frequency);
                    read += 1;
                } else { crate::perf::dropped(); }
            }
            made.back.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
        }
        marks.clear();
        read
    }
    pub(super) fn perf_reset(&self) {
        if self.perf.made.get().is_none() { return; }
        self.perf.resolved.store(false, std::sync::atomic::Ordering::Relaxed);
        self.perf.open.store(false, std::sync::atomic::Ordering::Relaxed);
        for count in &self.perf.counts { count.store(0, std::sync::atomic::Ordering::Relaxed); }
        // No wait: abandon unsubmitted recordings without reading their buffer.
        if let Ok(mut marks) = self.perf.marks.try_lock() { marks.clear(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::Interface;

    #[test]
    fn resolved_pairs_are_consumed_only_after_the_existing_fence() {
        let Some(h) = host() else { return; };
        let list = h.new_list().unwrap();
        // Exercise query/readback lifecycle without changing process-global
        // environment variables to enable the reporter in unrelated tests.
        let made = list.perf.made().expect("direct queue timestamp support");
        list.perf.marks.lock().unwrap().push(Gpu::Compute);
        // SAFETY: our open direct list and two valid, distinct query indices.
        unsafe {
            list.list.EndQuery(&made.heap, D3D12_QUERY_TYPE_TIMESTAMP, 0);
            list.list.EndQuery(&made.heap, D3D12_QUERY_TYPE_TIMESTAMP, 1);
        }
        list.close();
        assert!(list.perf.resolved.load(std::sync::atomic::Ordering::Relaxed));
        {
            let mut submitted = h.submitted.lock().unwrap_or_else(|e| e.into_inner());
            *submitted += 1;
            // SAFETY: closed list and live objects, serialized with the host's
            // own submissions. This wait is test-only, never profiler code.
            unsafe {
                h.queue.ExecuteCommandLists(&[Some(list.list.cast().unwrap())]);
                h.queue.Signal(&h.fence, *submitted).unwrap();
                h.fence.SetEventOnCompletion(*submitted, h.event).unwrap();
                assert_eq!(windows::Win32::System::Threading::WaitForSingleObject(h.event, u32::MAX).0, 0);
            }
        }
        let expected = 1 + usize::from(list.perf.open.load(std::sync::atomic::Ordering::Relaxed));
        assert_eq!(list.perf_completed(), expected);
        assert!(list.perf.marks.lock().unwrap().is_empty());
        assert!(!list.perf.resolved.load(std::sync::atomic::Ordering::Relaxed));
        // An abandoned recording is discarded without resolving/reading it.
        list.perf.marks.lock().unwrap().push(Gpu::Draw);
        list.perf_reset();
        assert!(list.perf.marks.lock().unwrap().is_empty());
    }
}
