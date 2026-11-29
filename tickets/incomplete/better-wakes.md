- [x] research how to do better wakes
- [x] download a good boat model from polyhaven if not already done that circles around the world leaving wakes in the water.
- [ ] should not be made of a bunch of ripples??
Decouple wakes from RippleField completely so RippleField goes back to handling impulsive point splashes (character jumps, treading, debris), and add a dedicated WakeSet / BoatWake binding on WaterMaterialExt:

    Continuous Polyline Trail (for the stern wash & curved turn history):

        Each active Boat records a ring buffer of trail nodes (pos_xz, tangent_xz, birth_time, speed) in a WakeTrail uniform (e.g., 32–48 nodes per boat).

        Instead of stepping discrete circles, wake.wesl finds the closest point on each capsule/polyline segment (s_along, u_lateral, age) in continuous arc-length coordinates:

            Turbulent foam band: Gaussian/smooth falloff across |u_lateral| / wake_width(age) where wake_width widens slowly from HULL_BEAM * 0.4 and intensity decays over ~20–30 s. Modulate with scrolling_fbm_2d (already in noise/fbm2d.wesl) stretched in (s_along, u_lateral) and feed into ctx.edge / ctx.foam in water.wesl plus subtle chaotic normal noise into ctx.slope.

            Curved V-arms: Two lateral ridges following |u_lateral| = hull_half_beam + tan(19.5°) * s_along along the curved path so when the ship turns around the 180.0 m circuit, the wake bends naturally behind it.

    Analytical Hull Kelvin Envelope (for the crisp bow wave & feather wavelets):

        Pass the boat's current (position_xz, heading, speed, hull_length, hull_beam) to both water_vertex.wesl and water.wesl.

        Transform (world_xz - boat_pos) into hull-local (along, side) coordinates:

            Bow crest: Localized raised ridge wrapping around the stem (along ≈ +HULL_LENGTH * 0.5) that feeds both vertex y displacement in water_vertex.wesl (the 0.5 m inner clipmap quads will resolve it cleanly) and steep slope + whitewater foam in water.wesl.

            Kelvin cusp / feather wavelets: Inside the |side| <= k * behind cone, evaluate angled wavelets stationary in the boat's frame (no moving circular bullseyes), giving crisp feathered crests along the V-arms and gentle transverse swells inside the V.

Pros: Zero extra render passes, zero aliasing on curved trails, physically displaces the bow wave in water_vertex.wesl, integrates natively with WATER_FOAM, WATER_OPTICS, and UnderwaterPostProcess, and works across the entire 360 × 360 m circuit regardless of where the camera is.