# The resource cache

The game keeps its loaded textures, models, and other resources in a [`ResourceCache`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/game::ResourceCache). [`ResourceCacheCreate`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/module/game##func-ResourceCacheCreate) allocates it, from the game's constructor, with the sizes in [`ResourceCacheCreateParams`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/game::ResourceCacheCreateParams). Its tables never grow.

## Handles

Every reference to a resource is a handle of its own. A model that uses a texture holds one, and so does each further model that uses the same texture, so there are far more handles than resources. Their number is limited by [`m_MaxNumHandles`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/game::ResourceCache##field-m_MaxNumHandles).

With the table full, a request for a resource, or for one more reference to a loaded one, returns an error and leaves the caller's handle null. [`TextureCacheGetTexture`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/module/graphics_engine::render_engine##func-TextureCacheGetTexture) does not check for that: on its way to standing in a texture that is not loaded yet, it writes to the null handle, and the game crashes with a read near address zero. Which of two instructions it dies at depends on whether the texture's stand-in was the request that failed.

## How full it gets

Loading a distant place holds the old place's handles until the new one's are loaded. From where the save starts to a farm 11 km away, measured in the capture harness with the mod loaded, [`m_NumHandles`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/game::ResourceCache##field-m_NumHandles) goes from about 210,000 to a peak that varied between 449,000 and 509,000 over seven loads, all within 13% of the game's limit and the highest within 1%. Three loads on the same day crashed. About 60% of the handles are textures'. The count stays high after the load and does not grow from one trip to the next: eight trips between the farm and the capital peaked between 398,000 and 441,000.

Whether the flat game comes as close is not measured. The mod's longer level-of-detail distances are not the reason: a load without them peaked at 450,000.

With the table shrunk to 440,000, the same load crashed at the same instruction. With 1,048,576, none of the eleven that followed did.
