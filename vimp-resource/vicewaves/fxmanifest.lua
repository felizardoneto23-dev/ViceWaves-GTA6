fx_version 'cerulean'
-- If your VI:MP manifest parser strictly checks FiveM game tokens, swap 'gta6' -> 'gta5'.
game 'gta6'

name 'vicewaves'
author 'ViceWaves'
description 'Synchronized Custom Radio, 3D Nightclubs & Portable Speakers for VI:MP + ViceWaves'
version '0.1.0'
license 'MIT'

shared_scripts {
    'shared/config.lua',
}

server_scripts {
    'server/main.lua',
}

client_scripts {
    'client/main.lua',
}

client_exports {
    'SetVehicleStation',
    'PlaceSpeaker',
    'RemoveSpeaker',
    'GetActiveSource',
}

server_exports {
    'GetStationClock',
    'SetClubStation',
    'PlayClubTrack',
    'GetSyncSnapshot',
}
