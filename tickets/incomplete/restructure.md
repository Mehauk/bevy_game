1. move main.rs and related code to examples from subcrates and crates. 
2. refactor the crates and subcrates to remove any implementation details and create apis instead where required (for example rocks in water) (also move the probe into example)
3. Rework dir
   - crates/
     - bevy_script_menus/
     - bevy_shader_kit/
     - bevy_shader_kit_build/
     - bevy_splines/
   - examples/
     - world_geology_example/
     - world_water_example/
   - modules/ <- subcrates
     - world_geology
     - world_water/ 
   - src/