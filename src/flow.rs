//! Y18: söz ekranında akan zemin. Bulanık kapak küçük bir karede bükülüp döndürülür, ekran kartı
//! pencere boyutuna yumuşatarak büyütür. Görüntü zaten bulanık olduğu için küçük kare yeterli;
//! GPU shader'ı gerekmediğinden her çizicide ve sürücüde aynı çalışır.

pub const W: usize = 96;
pub const H: usize = 54;
const SRC: usize = 32;
/// Şarkı değişince eski renklerden yeniye geçiş süresi (sn).
const FADE: f32 = 1.2;

type Map = Vec<[f32; 3]>;

#[derive(Default)]
pub struct Flow {
    cur: Map,
    prev: Map,
    fade: f32,
    t: f32,
    /// Basın yumuşatılmış hâli: ani sıçrama zemini titretir.
    kick: f32,
}

impl Flow {
    /// Yeni kapak: SRC×SRC'ye indirgenir, renkler hafif doygunlaştırılır.
    pub fn set_source(&mut self, rgba: &[u8], w: usize, h: usize) {
        if w == 0 || h == 0 || rgba.len() < w * h * 4 {
            return;
        }
        let mut map = Vec::with_capacity(SRC * SRC);
        for y in 0..SRC {
            let (y0, y1) = (y * h / SRC, ((y + 1) * h / SRC).max(y * h / SRC + 1));
            for x in 0..SRC {
                let (x0, x1) = (x * w / SRC, ((x + 1) * w / SRC).max(x * w / SRC + 1));
                let mut c = [0.0f32; 3];
                for row in y0..y1 {
                    for col in x0..x1 {
                        let i = (row * w + col) * 4;
                        for k in 0..3 {
                            c[k] += rgba[i + k] as f32;
                        }
                    }
                }
                let n = ((y1 - y0) * (x1 - x0)) as f32;
                let c = c.map(|v| v / n);
                let lum = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
                map.push(c.map(|v| (lum + (v - lum) * 1.25).clamp(0.0, 255.0)));
            }
        }
        self.prev = std::mem::replace(&mut self.cur, map);
        self.fade = if self.prev.is_empty() { 1.0 } else { 0.0 };
    }

    /// Zamanı `dt` sn ilerletip kareyi RGBA olarak yazar; kaynak yoksa false.
    pub fn render(&mut self, dt: f32, bass: f32, out: &mut [u8]) -> bool {
        if self.cur.is_empty() || out.len() != W * H * 4 {
            return false;
        }
        self.t += dt;
        self.kick += (bass - self.kick) * if bass > self.kick { 0.5 } else { 0.15 };
        let bend = 0.13 + 0.035 * self.kick;
        if self.fade < 1.0 {
            self.fade = (self.fade + dt / FADE).min(1.0);
            if self.fade >= 1.0 {
                self.prev = Map::new();
            }
        }
        let k = self.fade * self.fade * (3.0 - 2.0 * self.fade);
        let t = self.t;
        // İki katman zıt yönde, yaklaşık 40 ve 60 sn'de bir tur döner
        let (s1, c1) = (t * 0.157).sin_cos();
        let (s2, c2) = (-t * 0.105 + 1.9).sin_cos();
        let cols: [(f32, f32); W] = std::array::from_fn(|x| {
            let px = ((x as f32 + 0.5) / W as f32 - 0.5) * (W as f32 / H as f32);
            (px, 0.20 * (px * 2.7 - t * 0.27).sin())
        });
        for y in 0..H {
            let py = (y as f32 + 0.5) / H as f32 - 0.5;
            let row = 0.20 * (py * 3.1 + t * 0.31).sin();
            for (x, &(px, col)) in cols.iter().enumerate() {
                // Alan bükme: koordinat iki kez yumuşak dalgayla kaydırılır
                let ax = px + row;
                let ay = py + col;
                let bx = ax + bend * fast_sin(ay * 4.3 - t * 0.37);
                let by = ay + bend * fast_sin(ax * 3.9 + t * 0.33);
                let (u1, v1) = (bx * c1 - by * s1, bx * s1 + by * c1);
                let (u2, v2) = (by * s2 + ax * c2, by * c2 - ax * s2);
                let m = 0.5 + 0.42 * fast_sin(bx * 2.3 + by * 1.9 + t * 0.23);
                let at = |map: &Map| -> [f32; 3] {
                    let a = sample(map, u1 * 0.55 + 0.5, v1 * 0.55 + 0.5);
                    let b = sample(map, u2 * 0.42 + 0.46, v2 * 0.42 + 0.56);
                    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * m)
                };
                let mut c = at(&self.cur);
                if k < 1.0 && !self.prev.is_empty() {
                    let p = at(&self.prev);
                    c = std::array::from_fn(|i| p[i] + (c[i] - p[i]) * k);
                }
                let i = (y * W + x) * 4;
                for j in 0..3 {
                    out[i + j] = (c[j] + 0.5) as u8;
                }
                out[i + 3] = 255;
            }
        }
        true
    }
}

/// Parabolle yaklaşık sinüs (hata < 0,002): piksel başına üç kez çağrılır, libm burada pahalı.
fn fast_sin(x: f32) -> f32 {
    let r = x * std::f32::consts::FRAC_1_PI * 0.5;
    let r = r - (r + if r < 0.0 { -0.5 } else { 0.5 }) as i32 as f32;
    let y = r * (8.0 - 16.0 * r.abs());
    y + 0.225 * (y * y.abs() - y)
}

/// Kenarlarda aynalanan çift doğrusal örnekleme (dikiş görünmez). Koordinat -1..2 aralığındadır.
fn sample(map: &Map, u: f32, v: f32) -> [f32; 3] {
    let wrap = |x: f32| {
        let m = x.abs();
        (if m > 1.0 { 2.0 - m } else { m }).clamp(0.0, 1.0) * (SRC - 1) as f32
    };
    let (x, y) = (wrap(u), wrap(v));
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(SRC - 1), (y0 + 1).min(SRC - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let (a, b, c, d) = (&map[y0 * SRC + x0], &map[y0 * SRC + x1], &map[y1 * SRC + x0], &map[y1 * SRC + x1]);
    std::array::from_fn(|i| {
        let top = a[i] + (b[i] - a[i]) * fx;
        let bot = c[i] + (d[i] - c[i]) * fx;
        top + (bot - top) * fy
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(f: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
        (0..64 * 64).flat_map(|i| { let c = f(i % 64, i / 64); [c[0], c[1], c[2], 255] }).collect()
    }

    fn diff(a: &[u8], b: &[u8]) -> f32 {
        a.iter().zip(b).map(|(x, y)| x.abs_diff(*y) as f32).sum::<f32>() / a.len() as f32
    }

    #[test]
    fn flat_color_stays_flat_and_fades() {
        let mut f = Flow::default();
        let mut out = vec![0; W * H * 4];
        assert!(!f.render(0.033, 0.0, &mut out));
        f.set_source(&img(|_, _| [90, 90, 90]), 64, 64);
        assert!(f.render(0.033, 0.0, &mut out));
        assert!(out.chunks(4).all(|p| p == [90, 90, 90, 255]));
        // Yeni kapak ani değil, yumuşak gelir
        f.set_source(&img(|_, _| [200, 200, 200]), 64, 64);
        f.render(0.033, 0.0, &mut out);
        assert!(out[0] < 95, "{}", out[0]);
        f.render(FADE, 0.0, &mut out);
        assert_eq!(out[0], 200);
    }

    #[test]
    fn motion_is_smooth_but_visible() {
        let mut f = Flow::default();
        f.set_source(&img(|x, y| [(x * 4) as u8, (y * 4) as u8, 255 - (x * 4) as u8]), 64, 64);
        let (mut a, mut b, mut c) = (vec![0; W * H * 4], vec![0; W * H * 4], vec![0; W * H * 4]);
        f.render(0.033, 0.0, &mut a);
        f.render(0.033, 0.0, &mut b);
        f.render(3.0, 0.0, &mut c);
        assert!(diff(&a, &b) < 1.5, "kare arası sıçrama: {}", diff(&a, &b));
        assert!(diff(&a, &c) > 8.0, "3 sn'de hareket görünmüyor: {}", diff(&a, &c));
    }

    #[test]
    fn fast_sin_is_close() {
        for i in -20_000..20_000 {
            let x = i as f32 * 0.01;
            assert!((fast_sin(x) - x.sin()).abs() < 0.002, "{x}");
        }
    }

    /// Elle: `cargo test --release flow::tests::cost -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn cost() {
        let mut f = Flow::default();
        f.set_source(&img(|x, y| [(x * 4) as u8, (y * 4) as u8, 80]), 64, 64);
        let mut out = vec![0; W * H * 4];
        let s = std::time::Instant::now();
        for _ in 0..300 {
            f.render(0.033, 0.0, &mut out);
        }
        println!("kare başına {:?}", s.elapsed() / 300);
    }
}
