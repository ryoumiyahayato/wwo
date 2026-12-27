# Aircraft map visual preview
Baseline: 73947669fa91c65cedd6b618b0e2c74c764f238e.
Enable with the **process-local** variable WWO_AIRCRAFT_MAP_PREVIEW=1; it is disabled by default.
In a private --play --background preview session, enter the military map, zoom until Paris is on-screen at 350 m/pixel or closer, and dismiss modals/selection cards. One noninteractive model moves on a six-second visual orbit, even while the simulated clock is paused. Exiting the military map or zooming out stops the preview and its redraw timer. Paris is a display reference, not an airfield or a historical claim.
The implementation reuses the normal scene mesh pipeline. No actual flight simulation, unit state, battle state, save schema, other checkout, registered build, remote or shortcut is changed. Rendering validation is separate.
Model source: user-owned WWO_20种飞机_基础白模_源码GLB_UV_Godot_v1.zip, member WWO_Aircraft20_Base_v1/assets/19_transport_twin_lod2.glb.
Original SHA-256: 2c6fccb6c52c9f6d305c861e72084f2849731f3b3b24f99596cc1e3ed2f38807.
