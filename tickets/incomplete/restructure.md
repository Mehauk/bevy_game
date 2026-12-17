1. move main.rs and related code to examples from subcrates and crates. 
2. refactor the crates and subcrates to remove any implementation details and create apis instead where required (for example rocks in water) (also move the probe into example)
3. move any assets that are only used in example to example_assets
4. Reworked dir
   - crates/
     - bevy_script_menus/
     - bevy_shader_kit/
     - bevy_shader_kit_build/
     - bevy_splines/
   - examples/
     - example_assets/
     - world_geology_example/
     - world_water_example/
   - modules/ <- subcrates
     - world_geology
     - world_water/ 
   - src/
5. use sub repos and fix git histories
   - examples can be its own repo
   - individual crates and modules (subcrates) also become their own repo