--!strict
-- Placeholder overwritten at runtime by plugins/vicewaves_audio.asi with live shared-memory pointers.
return {
    header = nil :: string?,
    buf0 = {} :: { string },
    buf1 = {} :: { string },
    tile_dim = 256,
    tiles = {} :: { string },
    wheel_tiles = {} :: { string },
    header_ui = nil :: any,
    footer_ui = nil :: any,
    toast_ui = nil :: any,
}
