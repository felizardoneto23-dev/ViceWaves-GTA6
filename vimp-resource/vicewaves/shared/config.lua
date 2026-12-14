Config = {}

-- Periodic server clock sync interval and client drift tolerance before seeking
Config.SyncIntervalMs = 5000
Config.DriftResyncSecs = 2.5

-- Spatial 3D world audio limits
Config.MaxSpeakersPerPlayer = 1
Config.MaxGlobalSpeakers = 16
Config.SpeakerRange = 28.0
Config.VehicleExteriorRange = 26.0

-- How client/main.lua delivers JSON commands to vicewaves_audio.asi.
-- Options:
--   * 'auto' : tries registered VI:MP / ViceHook native export first, then local event
--   * 'event': emits Config.Bridge.CommandEvent for a custom client bridge
Config.Bridge = {
    Mode = 'auto',
    CommandEvent = 'vicewaves:bridge:cmd',
}

-- Master playlist catalog for server-side clock sync.
-- Replace/extend `tracks` with the exact filenames & durations (seconds) distributed
-- in your server's `vicewaves_stations/<station_id>/` folders.
Config.Stations = {
    ['01_CDR_2000'] = {
        name = 'CD-R 2000',
        mode = 'radio',
        club = false,
        tracks = {
            { file = '01_Lan_House_Nostalgia.wav', duration = 180 },
        },
    },
    ['02_Rewind_80_90'] = {
        name = 'Rewind 80/90',
        mode = 'radio',
        club = false,
        tracks = {
            { file = '01_Fita_K7_Lado_A.wav', duration = 185 },
        },
    },
    ['03_SubZero_140'] = {
        name = 'SubZero 140',
        mode = 'radio',
        club = false,
        tracks = {
            { file = '01_Sub_Pressure_140BPM.wav', duration = 190 },
        },
    },
    ['04_Afterhours'] = {
        name = 'Afterhours',
        mode = 'radio',
        club = false,
        tracks = {
            { file = '01_Club_Groove_126BPM.wav', duration = 200 },
        },
    },
    ['05_Brasilidades_FM'] = {
        name = 'Brasilidades FM',
        mode = 'radio',
        club = false,
        tracks = {
            { file = '01_O_Som_do_Churrasco.wav', duration = 195 },
        },
    },
    ['06_Baile_da_Rua'] = {
        name = 'Baile da Rua',
        mode = 'radio',
        club = false,
        tracks = {
            { file = '01_Paredao_Beat_130BPM.wav', duration = 185 },
        },
    },
    ['07_Modo_Foco'] = {
        name = 'Modo Foco',
        mode = 'radio',
        club = false,
        tracks = {
            { file = '01_Pump_Session_136BPM.wav', duration = 190 },
        },
    },
    ['08_Estudio_Talk'] = {
        name = 'Estudio Talk',
        mode = 'podcast',
        club = false,
        tracks = {
            { file = '01_Vinheta_Estudio_Talk.wav', duration = 240 },
        },
    },
    ['09_Balada_VIP'] = {
        name = 'Balada & Club',
        mode = 'radio',
        club = true,
        tracks = {
            { file = '01_Vice_Nightclub_128BPM.wav', duration = 210 },
        },
    },
}

-- Pre-configured 3D nightclub zones (matching GTA VI build 1.0.2.1 interior IDs)
Config.Clubs = {
    nine1nine = {
        name = 'NINE1NINE',
        x = -676.77,
        y = 499.45,
        z = 2.86,
        interior_id = 217089,
        room_key = 199779901,
        range = 54.0,
        door_range = 22.0,
        reverb = 0.25,
        station_id = '09_Balada_VIP',
    },
}
