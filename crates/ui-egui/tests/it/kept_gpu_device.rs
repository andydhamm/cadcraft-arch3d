//! Every GPU test's render state is on the one device `kept_gpu` keeps for the process, so no test
//! destroys a device while another opens one (the Vulkan loader race, 2026-12-16).

#[test]
fn render_states_made_on_many_threads_share_the_kept_device() {
    let first = crate::kept_gpu::render_state(Default::default());
    let threads: Vec<_> = (0..8).map(|_| std::thread::spawn(|| crate::kept_gpu::render_state(Default::default()).device.clone())).collect();
    for t in threads {
        let device = t.join().expect("a render state from another thread");
        assert!(device == first.device, "each render state is on the kept device, not a new one");
    }
}
