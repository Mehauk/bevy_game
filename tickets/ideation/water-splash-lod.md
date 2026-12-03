- [ ] Add effect for object fallking in water (reverse teardrop)
  - [-] ~~this can be a flat effect jsut ensuring it is always facing the observer?~~
- [ ] Add water splash, particles, effects in general
  - [ ] waves, backlash, waves crashing against terrain, objects falling in water, ...
- [ ] Add water splash, particles, effects for moving objects
- [ ] boat or dynamic swimmer movement/animation alinged
- [ ] Lodify 

**Yes, the ideas all make sense visually, but as an engineering ticket it's too vague and bundles 4 separate systems together.** If you tried to implement it as written, you'd hit ambiguities on every line.

Here is a line-by-line breakdown of what works, what's ambiguous, and the technical gotchas to watch out for:

---

### 1. *"Add effect for object falling in water (reverse teardrop) — this can be a flat effect just ensuring it is always facing the observer?"*
* **Makes sense, with two clarifications:**
  * **"Reverse teardrop" shape:** Be explicit which silhouette you mean:
    * A standard teardrop (`💧`) is wide at the base and pointed at the top (looks like a rising water spike/jet).
    * An *inverted* teardrop is pointed at the water impact point and wide/flared at the top (looks like an erupting crown/plume). Usually a great entry splash combines an upward-flaring **crown** + a tall **central jet** + an **expanding water surface ring**.
  * **"Flat effect always facing the observer" (Billboard gotcha):** Yes, a camera-facing billboard (animated sprite sheet or procedural shader quad) is standard for splash plumes—**but don't use a full spherical billboard**. If your camera looks down from above (e.g. `45°–80°` pitch behind a boat/swimmer), a spherical billboard tilts backward and looks like a sticker lying flat on the water.
    * Use a **Y-axis (cylindrical) billboard** so it always stays vertical while rotating horizontally toward the camera, and either cross-fade it out at steep top-down angles or pair it with a **horizontal ring / cross-quad + expanding wave ripple** on the water surface so it still reads cleanly from overhead.

---

### 2. *"Add water splash, particles, effects in general — waves, backlash, waves crashing against terrain, objects falling in water, ..."*
* **Too broad for one checkbox—this mixes three completely different systems:**
  1. **Shoreline crashing & "backlash" (backwash?):** Water surging up a beach, breaking where wave height exceeds water depth, and receding down the slope is primarily a **water shader / terrain-depth feature** (not particles), though steep rock/cliff impacts can also emit spray particles. *(Also clarify "backlash"—do you mean **backwash** retreating from shore, or **recoil/reflected waves** bouncing off terrain/cliffs?)*
  2. **Impact ripples ("objects falling in water"):** An object dropping into water needs **both** an upward splash particle burst **and** a radial ripple/ring on the water surface itself (in the wake/wave shader). Particles alone look pasted on top of dead water.
  3. **General particle system:** Right now this implies building a reusable particle emitter/renderer (billboard quads with gravity, drag, size-over-life, alpha/foam shading, lighting/fog/underwater clipping) rather than one-off effects.

---

### 3. *"Add water splash, particles, effects for moving objects"*
* **Makes total sense** (bow spray, stern rooster-tail/churn, swimmer hand/foot splashes).
* **Key architecture point:** This should be driven by your existing wake/motion state (`speed`, `beam`, `length`, `breaks_surface()`, bow/stern world positions) rather than separate ad-hoc triggers—fast boats throw continuous bow spray; slow swimmers emit periodic stroke splashes; submerged objects emit none (or underwater bubbles instead).

---

### 4. *"boat or dynamic swimmer movement/animation aligned"*
* **Valid goal, wrong ticket (and underspecified):**
  * "Aligned" could mean several different things:
    * **Buoyancy / wave pitch & roll:** Sampling wave height at bow/stern/port/starboard so boats and swimmers tilt and bob with swells instead of staying rigid/flat.
    * **Turn banking / heading alignment:** Boat rolling slightly into turns; swimmer body pitching/aligning with 3D velocity when diving vs. surface swimming.
    * **Animation-to-motion sync:** Swimmer stroke cadence scaling with speed, and splashes/wakes pulsing in sync with arm/kick cycles.
  * This is **gameplay/animation/physics work**, not particle VFX, and deserves its own ticket with specific behaviors listed.

---

### Suggested way to clean up the ticket

If you split it into clear, buildable pieces, it becomes much easier to scope:

1. **Ticket A — Particle / Splash VFX Foundation + Moving & Impact Splashes**
   * Build lightweight billboard particle/plume system (supports gravity, drag, Y-cylindrical vs. spherical billboarding, time-of-day lighting/fog).
   * Object water-entry splash: Y-billboard plume (crown/jet) + radial surface ripple impulse.
   * Moving object spray: bow spray & stern mist scaled by speed and vessel size; swimmer stroke splashes when on surface.
2. **Ticket B — Shoreline Wave Breaking & Backwash (Water Shader + Cliff Spray)**
   * Shader-driven shore break foam, wave steepness/depth breaking, and retreating backwash on shallow beaches.
   * Optional spray particles when swells hit steep terrain/cliffs.
3. **Ticket C — Boat & Swimmer Wave Alignment / Animation Sync**
   * Sample water height/normal across hull/body points for pitch, roll, and bobbing.
   * Sync swimmer stroke animation speed (and dive transition) with movement velocity and surface state.

---

### 1. A better way to do the water-entry splash ("reverse teardrop")

Yes—a single flat camera-facing billboard breaks down quickly in a 3D water game (especially when looking down from a boat/third-person camera, where the quad looks paper-thin or tilted flat on the water).

A much better approach—especially in a shader-driven Bevy/WESL setup—is a **procedural 3D crown/jet mesh + tiny velocity-stretched droplets + surface ripple**:

#### A. Deforming 3D Splash Mesh (replaces the flat billboard)
Instead of a flat quad, use a lightweight **open 3D lathe/ring mesh** (a subdivided cylinder flared like a crown/vase, optionally paired with a narrow inner tapered column for the central jet) driven by a custom shader:
* **Why it's better than a billboard:**
  * Works from **every angle**—horizontal, 45° chase cam, and straight-down aerial view (from above you see a real 3D circular splash ring opening outward).
  * **Zero billboard flipping/tilting artifacts** and far less overdraw than stacked alpha quads.
* **How it animates (`t = age / lifetime`):**
  * **Vertex shader:** Starts tight at entry (`t = 0`), flares outward & upward into a crown/teardrop silhouette, adds radial lobes (`sin(angle * N)`) so the rim breaks into splash fingers, and collapses downward under gravity at the end.
  * **Fragment shader:** Scrolls cellular/noise alpha upward along UV `y`, uses `edge_fade` / depth comparison so the base blends softly into the water plane, and samples your existing `SkyColors` / sun lighting so it darkens naturally at dusk/night.

#### B. Hybrid Polish (for hero/close impacts)
Pair that 3D mesh with two cheap companions:
1. **10–25 tiny droplet sprites (`velocity-aligned` quads):** Small droplets flung outward in ballistic arcs (`p0 + v0*t + 0.5*g*t^2` computed in the vertex shader—zero CPU simulation after spawn). Small stretched droplets look volumetric from any angle and break up the clean mesh edge.
2. **An expanding surface ripple ring** in `wake.wesl` / `water.wesl` so the splash visibly disturbs the waves.

---

### 2. LOD for *all* of these systems

For water VFX, LOD shouldn't just use `distance`—use **apparent importance (`object_size / distance`) + frustum visibility + hard pool caps**. A huge ship sinking 250 m away still needs a splash; a small swimmer 120 m away doesn't.

#### A. Splashes & Moving-Object Particles (Bow Spray, Stern Churn, Impacts)
* **Tier 0 — Near (`dist / size < ~25`):** Full 3D crown/jet mesh + full droplet burst + expanding surface wave ring; continuous bow spray & swimmer stroke splashes.
* **Tier 1 — Mid (`25..75`):** **Area-preserving reduction**—cut droplet count by `70–80%` and slightly increase remaining droplet size/opacity so volume looks the same at 1/4 the overdraw. Keep simplified plume mesh for impacts; disable minor swimmer stroke splashes.
* **Tier 2 — Far (`75..200`):** Skip 3D splash meshes and particles for normal movement. Large impacts drop to a **single cheap surface foam flash / wake ring** (or 1 simple billboard).
* **Tier 3 — Culled (`> 200` or off-screen):** Don't spawn at all.
* **Zero-CPU simulation + Budget Cap:**
  * Integrate particle arcs analytically in the vertex shader (`spawn_time`, `p0`, `v0`) so active particles cost **zero CPU per frame** after spawning.
  * Keep a fixed-size ring buffer / priority pool (e.g. max 512–1024 active droplets) so simultaneous splashes never tank framerate.

#### B. Wakes & Impact Ripples (`WakeSet` / `WakeSurge`)
* **Priority Packing:** Weight `pack_wakes` by `(gain * beam) / max(distance, 10.0)` instead of raw `gain` alone—that way distant huge ships don't steal GPU `WakeSurge` slots from nearby boats/swimmers.
* **Shader LOD:** Beyond a distance threshold (or via `fwidth` / pixel footprint), skip fine cellular foam lacing and sharp normal perturbation in `wake.wesl`, keeping only cheap broad foam tint + macro height, and early-out completely outside `reach`.

#### C. Shoreline Wave Crashing & Backwash
* **Frustum + Distance Culling for Cliff Spray:** Only spawn breaking-wave spray particles along shorelines **inside the camera frustum** and within `~100 m`. Never simulate/emit shoreline spray behind the camera or 1 km down the coast.
* **Shader Anti-Aliasing & Detail Fade:**
  * Fade out high-frequency shore backwash ripples and cellular breaking foam smoothly with distance (`smoothstep(250.0, 80.0, view_dist)`) and `fwidth` filtering so distant beaches don't shimmer.
  * Keep the existing `ctx.depth > max_shore_depth` early-out so open ocean pays zero cost for shoreline math.

#### D. Boat & Swimmer Wave Alignment (Buoyancy & Animation)
* **Near (`< 60 m`):** Multi-point water sampling (e.g. bow, stern, port, starboard) for true pitch + roll + heave over swells/wakes; full swimmer stroke cadence sync + dive transitions.
* **Mid (`60–180 m`):** **1 water height sample + analytical swell slope** (instead of 4 hull points) for approximate tilt, disable wake/spray triggers, throttle updates to `20–30 Hz` with interpolation.
* **Far (`> 180 m` or outside frustum):** Coarse swell height only (or flat `sea_level`) updated at `5–10 Hz`, no buoyancy tilt or stroke-synced VFX.