use dust_core::{
    gpu::{
        engine_3d::{
            Polygon, RendererTx, RenderingState as CoreRenderingState, ScreenVertex, SoftRendererRx,
        },
        Scanline, SCREEN_HEIGHT,
    },
    utils::mem_prelude::*,
};
use crate::{Renderer, RenderingData};
use std::{
    cell::UnsafeCell,
    hint,
    panic::{self, AssertUnwindSafe},
    sync::{
        atomic::{AtomicBool, AtomicU8, Ordering},
        Arc, Mutex, OnceLock,
    },
    thread,
};

pub struct Scene {
    pub colors: Box<[u32]>,
    pub depths: Box<[u32]>,
    pub lines: usize,
}

struct SharedData {
    rendering_data: Box<UnsafeCell<RenderingData>>,
    scanline_buffer: Box<UnsafeCell<[Scanline<u32>; SCREEN_HEIGHT]>>,
    depth_buffer: Box<UnsafeCell<[Scanline<u32>; SCREEN_HEIGHT]>>,
    scene: Arc<Mutex<Scene>>,
    processing_scanline: AtomicU8,
    stopped: AtomicBool,
    pending: AtomicBool,
    eager: Arc<AtomicBool>,
    worker: OnceLock<thread::Thread>,
}

impl SharedData {
    fn launch(&self) {
        self.processing_scanline.store(u8::MAX, Ordering::Release);
        self.worker.get().unwrap().unpark();
    }
}

unsafe impl Sync for SharedData {}

pub struct Tx {
    shared_data: Arc<SharedData>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Tx {
    fn wait_for_frame_end(&self) {
        while {
            let processing_scanline = self.shared_data.processing_scanline.load(Ordering::Acquire);
            processing_scanline == u8::MAX || processing_scanline < SCREEN_HEIGHT as u8
        } {
            hint::spin_loop();
        }
    }
}

impl RendererTx for Tx {
    fn set_capture_enabled(&mut self, _capture_enabled: bool) {}

    fn swap_buffers(
        &mut self,
        vert_ram: &[ScreenVertex],
        poly_ram: &[Polygon],
        state: &CoreRenderingState,
    ) {
        self.wait_for_frame_end();
        unsafe { &mut *self.shared_data.rendering_data.get() }.prepare(vert_ram, poly_ram, state);
    }

    fn repeat_last_frame(&mut self, state: &CoreRenderingState) {
        self.wait_for_frame_end();
        unsafe { &mut *self.shared_data.rendering_data.get() }.repeat_last_frame(state);
    }

    fn start_rendering(
        &mut self,
        texture: &Bytes<0x8_0000>,
        tex_pal: &Bytes<0x1_8000>,
        state: &CoreRenderingState,
    ) {
        self.wait_for_frame_end();
        unsafe { &mut *self.shared_data.rendering_data.get() }.copy_vram(texture, tex_pal, state);

        let eager = self.shared_data.eager.load(Ordering::Relaxed);
        self.shared_data.pending.store(!eager, Ordering::Relaxed);
        if eager {
            self.shared_data.launch();
        }
    }

    fn skip_rendering(&mut self) {}
}

impl Drop for Tx {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            self.shared_data.stopped.store(true, Ordering::Relaxed);
            thread.thread().unpark();
            let _ = thread.join();
            self.shared_data
                .processing_scanline
                .store(SCREEN_HEIGHT as u8, Ordering::Relaxed);
        }
    }
}

#[derive(Clone)]
pub struct Rx {
    next_scanline: u8,
    shared_data: Arc<SharedData>,
}

impl Rx {
    pub fn scene(&self) -> Arc<Mutex<Scene>> {
        Arc::clone(&self.shared_data.scene)
    }

    pub fn eager(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.shared_data.eager)
    }

    fn wait_for_line(&self, line: u8) {
        while {
            let processing_scanline = self.shared_data.processing_scanline.load(Ordering::Acquire);
            processing_scanline == u8::MAX || processing_scanline <= line
        } {
            hint::spin_loop();
        }
    }
}

impl SoftRendererRx for Rx {
    fn start_frame(&mut self) {
        self.next_scanline = 0;
    }

    fn read_scanline(&mut self) -> &Scanline<u32> {
        if self.shared_data.pending.swap(false, Ordering::Relaxed) {
            self.shared_data.launch();
        }
        self.wait_for_line(self.next_scanline);
        let result =
            unsafe { &(&*self.shared_data.scanline_buffer.get())[self.next_scanline as usize] };
        let y = self.next_scanline as usize;
        let depths = unsafe { &(&*self.shared_data.depth_buffer.get())[y] };
        let mut scene = self.shared_data.scene.lock().unwrap_or_else(|e| e.into_inner());
        scene.colors[y * 256..][..256].copy_from_slice(&result.0);
        scene.depths[y * 256..][..256].copy_from_slice(&depths.0);
        scene.lines += 1;
        self.next_scanline += 1;
        result
    }

    fn skip_scanline(&mut self) {
        self.next_scanline += 1;
    }
}

pub fn init() -> (Tx, Rx) {
    let shared_data = Arc::new(unsafe {
        SharedData {
            rendering_data: Box::new_zeroed().assume_init(),
            scanline_buffer: Box::new_zeroed().assume_init(),
            depth_buffer: Box::new_zeroed().assume_init(),
            scene: Arc::new(Mutex::new(Scene {
                colors: vec![0; 256 * SCREEN_HEIGHT].into(),
                depths: vec![0; 256 * SCREEN_HEIGHT].into(),
                lines: 0,
            })),
            processing_scanline: AtomicU8::new(SCREEN_HEIGHT as u8),
            stopped: AtomicBool::new(false),
            pending: AtomicBool::new(false),
            eager: Arc::new(AtomicBool::new(true)),
            worker: OnceLock::new(),
        }
    });
    let rx = Rx {
        next_scanline: 0,
        shared_data: Arc::clone(&shared_data),
    };
    let owner = Arc::clone(&shared_data);
    let worker =
                thread::Builder::new()
                    .name("3D rendering".to_owned())
                    .spawn(move || {
                        let mut raw_renderer = Renderer::new();
                        loop {
                            if shared_data.stopped.load(Ordering::Relaxed) {
                                return;
                            }
                            if shared_data
                                .processing_scanline
                                .compare_exchange(u8::MAX, 0, Ordering::Acquire, Ordering::Acquire)
                                .is_ok()
                            {
                                let drawn = panic::catch_unwind(AssertUnwindSafe(|| {
                                let rendering_data = unsafe { &*shared_data.rendering_data.get() };
                                raw_renderer.start_frame(rendering_data);
                                raw_renderer.render_line(0, rendering_data);
                                for y in 0..192 {
                                    let scanline =
                                        &mut unsafe { &mut *shared_data.scanline_buffer.get() }
                                            [y as usize];
                                    if y < 191 {
                                        raw_renderer.render_line(y + 1, rendering_data);
                                    }
                                    raw_renderer.postprocess_line(y, scanline, rendering_data);
                                    let depths = unsafe { &mut *shared_data.depth_buffer.get() };
                                    depths[y as usize].0.copy_from_slice(
                                        &raw_renderer.depth_buffer[y as usize + 1].0[1..257],
                                    );
                                    let _ = shared_data.processing_scanline.compare_exchange(
                                        y,
                                        y + 1,
                                        Ordering::Release,
                                        Ordering::Relaxed,
                                    );
                                }
                                }));
                                if drawn.is_err() {
                                    raw_renderer = Renderer::new();
                                    shared_data
                                        .processing_scanline
                                        .store(SCREEN_HEIGHT as u8, Ordering::Release);
                                }
                            } else {
                                thread::park();
                            }
                        }
                    })
                    .expect("couldn't spawn 3D rendering thread");
    let _ = owner.worker.set(worker.thread().clone());
    (
        Tx {
            shared_data: owner,
            thread: Some(worker),
        },
        rx,
    )
}
