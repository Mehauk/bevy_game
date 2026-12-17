# Commands

Generated at startup by the `docgen` plugin. Do not edit by hand.

The last `>`-separated segment of a name works as a shorthand when it is unique.

## buoyancy

- `buoyancy>props>spawn_buoyant_box` — Spawn a floating crate: <x> <y> <z> [density_ratio]

## camera

- `camera>angle_camera` — Angle the camera: <yaw_deg> <pitch_deg> [distance] (negative pitch looks down)
- `camera>camera_info` — Show the camera view mode, angles, distance and position
- `camera>follow_camera` — Release the camera back to following the character
- `camera>follow_entity` — Orbit a named entity: <name> [back] [height] (mouse orbits, wheel zooms)
- `camera>place_camera` — Pin the camera at a world point: <x> <y> <z> [yaw_deg] [pitch_deg]
- `camera>toggle_view_mode` — toggle between first and third person view

## character

- `character>increase_character_speed` — Increase character speed: <walk_add> [sprint_add] (e.g. 'increase_speed 2 4')
- `character>respawn_character` — Respawn character
- `character>set_character_speed` — Set walk and sprint speed: <walk> [sprint] (e.g. 'speed 10 20')

## debug_views

- `debug_views>debug_view` — Set, cycle, or list debug view layers
- `debug_views>list_debug_views` — List debug view layers and their modes

## dev

- `dev>toggle_debug_overlay` — Toggle debugging info overlay
- `dev>toggle_fps_overlay` — Toggle the FPS overlay
- `dev>toggle_wireframe` — Toggle global wireframe rendering

## distance_field

- `distance_field>toggle_distance_field` — Toggle distance field view

## integration

- `integration>boat>set_boat_speed` — Set the circling ship speed
- `integration>boat>toggle_boat` — Toggle the circling ship
- `integration>currents>toggle_currents` — Toggle tidal currents
- `integration>flood_sim>pour` — Pour water onto the land: <x> <z> [depth]
- `integration>flood_sim>rain` — Rain on the land in mm/s, 0 to stop: <rate>
- `integration>pause>toggle_should_pause_in_background` — Toggle pausing when the window loses focus
- `integration>post_process>toggle_underwater` — Toggle the underwater post-process effect
- `integration>ripples>toggle_splashes` — Toggle character splashes
- `integration>shader_kit>list_shaders` — List discovered shaders and live parameters
- `integration>shader_kit>rescan_shaders` — Rescan assets and mods for shaders
- `integration>shader_kit>set_shader_param` — Set a live shader parameter
- `integration>shader_kit>use_shader` — Switch the water shader
- `integration>water_commands>set_caustic_strength` — Set the caustic strength
- `integration>water_commands>set_chop_strength` — Set the FFT chop strength
- `integration>water_commands>set_coast_swash` — Set the coastal swash height
- `integration>water_commands>set_feather_depth` — Set the shore feather width
- `integration>water_commands>set_swell_strength` — Set the FFT swell strength
- `integration>water_commands>set_water_color` — Set the water dye color
- `integration>water_commands>set_water_level` — Set the water level
- `integration>water_commands>set_water_preset` — Set a coastal water preset
- `integration>water_commands>set_water_refraction` — Set the water refraction
- `integration>water_commands>set_wave_energy` — Set the wave energy
- `integration>water_commands>toggle_water_body_foam` — Toggle body foam
- `integration>water_commands>toggle_water_caustics` — Toggle water caustics
- `integration>water_commands>toggle_water_coast` — Toggle coastal waves
- `integration>water_commands>toggle_water_detail` — Toggle surface detail
- `integration>water_commands>toggle_water_dye` — Toggle water dye
- `integration>water_commands>toggle_water_fft` — Toggle FFT water
- `integration>water_commands>toggle_water_foam` — Toggle water foam
- `integration>water_commands>toggle_water_optics` — Toggle underwater light optics
- `integration>water_commands>toggle_water_refraction` — Toggle water refraction
- `integration>water_commands>toggle_water_ripples` — Toggle water ripples
- `integration>water_commands>toggle_water_swells` — Toggle ocean swells
- `integration>water_commands>toggle_water_tides` — Toggle the tides
- `integration>water_commands>toggle_water_wetness` — Toggle wet sand

## menu

- `menu>keyboard` — Toggle virtual keyboard overlay

## profiler

- `profiler>profiler_report` — Log frame time summary (avg/p95/p99/max) and worst spike
- `profiler>reset_profiler` — Clear recorded profiler samples and worst spike
- `profiler>set_spike_threshold` — Set spike warning threshold in ms: <ms> (0 disables warnings)
- `profiler>toggle_profiler` — Pause or resume the frame profiler

## ripples

- `ripples>splash` — Splash the water surface at <x> <z> [strength] [radius]

## screenshot

- `screenshot>screenshot` — Screenshot the camera view: [filename] [width height]
- `screenshot>screenshot_camera` — Screenshot a named camera: <camera_name> [filename]
- `screenshot>screenshot_window` — Screenshot the window including UI: [filename]

## terrain

- `terrain>regenerate_terrain` — Regenerate the terrain
- `terrain>set_beach` — Paint a beach preset on the terrain: <preset|off>
- `terrain>set_beach_ridges` — Set the beach ridge strength: <0..2>
- `terrain>set_day_length` — Set the length of a day
- `terrain>set_erosion_seed` — Set the erosion and geology seed
- `terrain>set_surface` — Paint a surface preset on the terrain: <preset|off> [r g b ...]
- `terrain>set_surface_wetness` — Set the painted surface wetness height: <-1..1>
- `terrain>set_terrain_generator` — Set the terrain generator
- `terrain>set_terrain_moss` — Swap the terrain moss layer: <name|default>
- `terrain>set_terrain_rock` — Swap the terrain cliff lithology: <name|default>
- `terrain>set_terrain_soil` — Swap the terrain soil layer: <name|default>
- `terrain>set_time_of_day` — Set the time of day
- `terrain>toggle_atmospheric_fog` — Toggle atmospheric fog
- `terrain>toggle_day_night_cycle` — Toggle the day/night cycle
- `terrain>toggle_erosion` — Toggle terrain erosion
- `terrain>toggle_fog_light_influence` — Toggle directional light fog influence

## wake

- `wake>toggle_wakes` — Toggle boat and swimmer wakes

## weather

- `weather>set_weather` — Pin the weather: <calm|moderate|storm|auto>
- `weather>set_weather_cycle` — Set the length of a weather cycle
- `weather>toggle_weather_cycle` — Toggle the weather cycle

