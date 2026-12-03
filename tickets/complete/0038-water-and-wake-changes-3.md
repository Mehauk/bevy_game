What you’re seeing comes from a few specific math and coordinate bugs in `crates/bevy_shader_kit/src/shaders/water/wake.wesl` (plus `water_vertex.wesl` / `water.wesl`).

---

### 1. Why "the stuff in the middle" looks pasted-on instead of water interaction

1. **The middle noise & foam are glued to the boat instead of staying in the water (`wake.wesl:186-204`):**
   ```wgsl
   let churn = scrolling_fbm_2d(vec2<f32>(along * 0.35, side * 0.9), time);
   let core = exp(-(side / band) * (side / band)) * lace * (0.5 + churn);
   ...
   let along_churn = scrolling_fbm_2d(vec2<f32>(along * 0.35 + 0.5, side * 0.9), time);
   let side_churn = scrolling_fbm_2d(vec2<f32>(along * 0.35, side * 0.9 + 0.5), time);
   ```
   `along` is measured backward from the moving boat (`0` at the boat). Because `churn`, `along_churn`, `side_churn`, and `cellular_seams_2d` sample `(along, side)` instead of world position `p`, the entire turbulent foam/bump patch **slides forward through the ocean at the boat's speed** like a rigid textured carpet dragged behind it. Real prop wash stays anchored in world water `p` as the boat leaves it behind.
   - On top of that, `+ 0.5` in `value_noise_2d` is half a grid cell (not a derivative step), and `WAKE_CHURN_SLOPE = 0.6` turns that into harsh, blocky normal lumps down the middle.

2. **The middle wash starts inside the middle of the boat (`wake.wesl:173`, `src/integration/wake.rs:76`):**
   `motion.position` is `boat.position` (the **center** of the `14.0 m` hull), so `along = 0.0` is midship and the stern is at `along = 7.0 m`.
   Because `sternward = smoothstep(0.0, beam, along)` ramps to `1.0` by `along = 3.4 m`, `core` foam, `chaos` normals, `wake_roller`, and `wake_arm_band` all start **inside the back half of the hull**—overlapping with `bow` and `stern` `wake_arc`—and push water **upward** (`+0.22`, `+0.16`, `+0.16 * cos(0)`) instead of leaving a subtle hull/stern depression behind the transom.

3. **`wake_roller` turns into one long flat mound in the middle at normal/high speeds (`wake.wesl:176, 180-183`):**
   `k = min(WAKE_GRAVITY / max(pace * pace, 0.25), WAKE_MAX_K)` gives `k = 0.27` ($\lambda = 23\text{ m}$) at `6 m/s` and `k = 0.068` ($\lambda = 92\text{ m}$) at `12 m/s`, multiplied by `cos(along * k)` (which starts at `+1.0` at `along = 0`). Beyond `~5 m/s`, the middle behind the boat isn't transverse ripples—it's just a 17m-wide, 20–90m-long positive hump.

---

### 2. Why the V-shape itself looks "placed along the boat"

1. **`wake_arm_band` cancels out its own wavelets (`wake.wesl:101-114`):**
   ```wgsl
   let arm_wedge = beam * 0.5 + arm * along;
   ...
   let edge = (abs(side) - wedge) / width;
   let phase = (along - abs(side) / arm) * k;
   ```
   Substitute `abs(side) = beam * 0.5 + arm * along` into `phase`:
   $$\text{phase} = \left(\text{along} - \frac{\text{beam}\cdot 0.5 + \text{arm}\cdot \text{along}}{\text{arm}}\right) k = -\frac{\text{beam}\cdot 0.5}{\text{arm}} k$$
   `along` cancels out completely! Along the entire V-arm ridge, `cos(phase)` is a **constant**, so instead of angled diverging **Kelvin feather wavelets**, it renders two smooth, static Gaussian V-walls (`exp(-edge * edge)`).

2. **`wake_arm_slope` barely narrows at boat speeds (`wake.wesl:82-85`):**
   ```wgsl
   const WAKE_ARMS_RUN: f32 = 4.3;
   let froude = speed / sqrt(WAKE_GRAVITY * max(length, 0.5));
   ```
   For the `14 m` pinnace, `sqrt(9.81 * 14.0) = 11.72 m/s`. At `6 m/s`, `froude = 0.51` (already above hull speed), yet `smoothstep(0.08, 4.3, 0.51)` is only `0.029`, keeping `arm = 2.92` (`~71°` half-angle). Even at `15 m/s`, `arm` is still `2.47` (`~68°`). Also `drive = clamp(pace / full_speed, 0.0, 1.0)` caps wake size at `full_speed = 6.0`, preventing fast speeds from making larger wakes (`0037`).

3. **`wake.yz` normals are tilted twice (`water_vertex.wesl:89, 120` + `water.wesl:86, 89`):**
   `water_vertex.wesl` tilts `out.world_normal` by `wake.yz`, and `water.wesl` initializes `pbr_input.N` from `in.world_normal` and tilts it by `wake.yz` a second time (and without mirroring the sign in `water_vertex.wesl` for `!front`).

---

### How to fix all of this cleanly

1. **Move the stern wash & trail behind the transom (`wake.wesl`):**
   Start `sternward` at `head.length * 0.5` instead of `0.0`:
   ```wgsl
   let stern_at = head.length * 0.5;
   let sternward = smoothstep(stern_at - beam * 0.35, stern_at + beam * 0.5, along);
   let trail_along = max(along - stern_at, 0.0);
   ```
   Use `trail_along` for `arm_wedge` (`beam * 0.5 + arm * trail_along`), `roller`, and `core` so the V-arms and wash emerge smoothly from the **stern** rather than inside midship, and apply a slight hull-displacement trough right behind the stern (`-stern_dip`) before the crest rises.

2. **Anchor the middle turbulence in world water `p`, with real normal derivatives (`wake.wesl`):**
   Pass `p` (already available in `wake_head_effects(..., p, time)`) into `scrolling_fbm_2d` / `cellular_seams_2d` (using e.g. `p * 0.45` and a small world-space gradient step `0.15` for `slope` instead of `+ 0.5` in `(along, side)`), and tone down `WAKE_CHURN_SLOPE` (`0.6 -> ~0.25`). The bubbles and eddies in the middle will stay in place in the ocean as the ship pulls away, and gently widen/fade with `age`.

3. **Give `wake_arm_band` real echelon wavelets (`wake.wesl`):**
   Tilt the wavelet phase steeper than `arm` so it actually oscillates along the V-arm:
   ```wgsl
   let phase = (along * 0.65 - abs(side) / max(arm * 1.4, 0.1)) * min(k * 2.5, 1.6);
   ```
   Now crests step diagonally outward along the V instead of drawing a flat solid V-bar.

4. **Fix speed-based V-angle & size scaling (`wake.wesl`, addressing `0037` too):**
   - Lower `WAKE_ARMS_RUN` from `4.3` to `~1.05` (with `WAKE_WIDE_SLOPE` ~ `4.2`, `WAKE_FAST_ARM` ~ `0.38`), so slow movement opens very wide and fast speeds (`6–15 m/s`) visibly sweep into a sharp V.
   - Allow `drive` to exceed `1.0` when `speed > full_speed` (e.g. `clamp(pace / max(head.full_speed, 0.1), 0.0, 2.2)` instead of `1.0`) and cap `k` floor for `wake_roller` (e.g. `max(k, 0.45)`) so high-speed boats get larger wakes and crisp visible stern rollers instead of a `92 m` flat hump.

5. **Apply `wake.yz` slope only in `water.wesl` (keep `wake.x` in `water_vertex.wesl`):**
   Remove `wave_normal = tilt_normal(wave_normal, wake.yz);` from `water_vertex.wesl` (lines `88-90`) so high-frequency wake normals aren't double-tilted or vertex-aliased.

If you'd like, I can write out the exact drop-in updated `wake_head_effects` / `wake.wesl` and `water_vertex.wesl` diff for you to paste in.