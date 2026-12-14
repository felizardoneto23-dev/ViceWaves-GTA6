-- Authoritative server-side master clocks, synced club DJs, car radios, and 3D speakers.

local stationClocks = {}
local clubStates = {}
local vehicleRadios = {}
local portableSpeakers = {}
local nextSpeakerSeq = 0

local function nowSecs()
    if type(os) == 'table' and type(os.time) == 'function' then
        return os.time()
    end
    return math.floor((GetGameTimer() or 0) / 1000)
end

local function cloneTable(tbl)
    local out = {}
    for k, v in pairs(tbl) do
        out[k] = type(v) == 'table' and cloneTable(v) or v
    end
    return out
end

local function isPlayerAdmin(src)
    if src == 0 then
        return true
    end
    if type(IsPlayerAceAllowed) == 'function' then
        return IsPlayerAceAllowed(src, 'vicewaves.admin') or IsPlayerAceAllowed(src, 'command')
    end
    return true
end

local function initMasterState()
    local t = nowSecs()
    for stationId, def in pairs(Config.Stations) do
        local firstTrack = (def.tracks and def.tracks[1]) or { file = '', duration = 180 }
        stationClocks[stationId] = {
            trackIndex = 1,
            trackFile = firstTrack.file or '',
            duration = math.max(10, tonumber(firstTrack.duration) or 180),
            startedAt = t,
            pinnedTrack = nil,
        }
    end
    for clubId, club in pairs(Config.Clubs) do
        clubStates[clubId] = cloneTable(club)
        clubStates[clubId].id = clubId
    end
end

local function advanceStationClock(stationId)
    local clock = stationClocks[stationId]
    local def = Config.Stations[stationId]
    if not clock or not def or not def.tracks or #def.tracks == 0 then
        return clock
    end

    local t = nowSecs()
    local elapsed = t - clock.startedAt
    if elapsed < clock.duration then
        return clock
    end

    local guard = 0
    while elapsed >= clock.duration and guard < 64 do
        clock.startedAt = clock.startedAt + clock.duration
        clock.pinnedTrack = nil
        clock.trackIndex = (clock.trackIndex % #def.tracks) + 1
        local tr = def.tracks[clock.trackIndex]
        clock.trackFile = tr.file or ''
        clock.duration = math.max(10, tonumber(tr.duration) or 180)
        elapsed = t - clock.startedAt
        guard = guard + 1
    end
    return clock
end

local function advanceAllClocks()
    for stationId in pairs(stationClocks) do
        advanceStationClock(stationId)
    end
end

local function countPlayerSpeakers(ownerSrc)
    local count = 0
    for _, sp in pairs(portableSpeakers) do
        if sp.owner == ownerSrc then
            count = count + 1
        end
    end
    return count
end

local function totalSpeakers()
    local count = 0
    for _ in pairs(portableSpeakers) do
        count = count + 1
    end
    return count
end

local function removeSpeakersOwnedBy(ownerSrc)
    local changed = false
    for spId, sp in pairs(portableSpeakers) do
        if sp.owner == ownerSrc then
            portableSpeakers[spId] = nil
            changed = true
        end
    end
    return changed
end

function GetStationClock(stationId)
    local clock = advanceStationClock(stationId)
    if not clock then
        return nil
    end
    local copy = cloneTable(clock)
    copy.elapsed = math.max(0, nowSecs() - clock.startedAt)
    return copy
end

function SetClubStation(clubId, stationId)
    local club = clubStates[clubId]
    if not club or not Config.Stations[stationId] then
        return false
    end
    club.station_id = stationId
    TriggerClientEvent('vicewaves:syncClub', -1, clubId, club)
    return true
end

function PlayClubTrack(clubId, stationId, trackQuery)
    local club = clubStates[clubId]
    local targetStation = (stationId and stationId ~= '' and stationId) or (club and club.station_id)
    if not targetStation or not Config.Stations[targetStation] then
        return false
    end
    if club then
        club.station_id = targetStation
        TriggerClientEvent('vicewaves:syncClub', -1, clubId, club)
    end

    local clock = stationClocks[targetStation]
    if not clock then
        return false
    end

    local t = nowSecs()
    clock.startedAt = t
    clock.pinnedTrack = trackQuery or ''
    clock.trackFile = trackQuery or clock.trackFile
    clock.duration = 240

    local def = Config.Stations[targetStation]
    if def and def.tracks and type(trackQuery) == 'string' and trackQuery ~= '' then
        local q = string.lower(trackQuery)
        for idx, tr in ipairs(def.tracks) do
            if string.find(string.lower(tr.file or ''), q, 1, true) then
                clock.trackIndex = idx
                clock.trackFile = tr.file
                clock.duration = math.max(10, tonumber(tr.duration) or 180)
                break
            end
        end
    end

    TriggerClientEvent('vicewaves:syncClock', -1, targetStation, clock, t)
    return true
end

function GetSyncSnapshot()
    advanceAllClocks()
    return {
        serverTime = nowSecs(),
        clocks = stationClocks,
        clubs = clubStates,
        vehicles = vehicleRadios,
        speakers = portableSpeakers,
    }
end

exports('GetStationClock', GetStationClock)
exports('SetClubStation', SetClubStation)
exports('PlayClubTrack', PlayClubTrack)
exports('GetSyncSnapshot', GetSyncSnapshot)

RegisterNetEvent('vicewaves:requestSync', function()
    local src = source
    TriggerClientEvent('vicewaves:syncSnapshot', src, GetSyncSnapshot())
end)

RegisterNetEvent('vicewaves:setVehicleStation', function(vehNetId, stationId)
    if type(vehNetId) ~= 'number' or vehNetId <= 0 then
        return
    end
    if stationId == nil or stationId == '' then
        vehicleRadios[vehNetId] = nil
    elseif Config.Stations[stationId] then
        vehicleRadios[vehNetId] = {
            stationId = stationId,
            updatedBy = source,
            updatedAt = nowSecs(),
        }
    else
        return
    end
    TriggerClientEvent('vicewaves:syncVehicle', -1, vehNetId, vehicleRadios[vehNetId])
end)

RegisterNetEvent('vicewaves:placeSpeaker', function(coords, interiorId, stationId)
    local src = source
    if type(coords) ~= 'table' or type(coords.x) ~= 'number' or type(coords.y) ~= 'number' or type(coords.z) ~= 'number' then
        return
    end
    local targetStation = Config.Stations[stationId] and stationId or '09_Balada_VIP'

    if countPlayerSpeakers(src) >= Config.MaxSpeakersPerPlayer then
        removeSpeakersOwnedBy(src)
    elseif totalSpeakers() >= Config.MaxGlobalSpeakers then
        return
    end

    nextSpeakerSeq = nextSpeakerSeq + 1
    local spId = ('sp_%d_%d'):format(src, nextSpeakerSeq)
    portableSpeakers[spId] = {
        id = spId,
        owner = src,
        x = coords.x,
        y = coords.y,
        z = coords.z,
        interior_id = tonumber(interiorId) or 0,
        station_id = targetStation,
    }
    TriggerClientEvent('vicewaves:syncSpeakers', -1, portableSpeakers)
end)

RegisterNetEvent('vicewaves:removeSpeaker', function()
    if removeSpeakersOwnedBy(source) then
        TriggerClientEvent('vicewaves:syncSpeakers', -1, portableSpeakers)
    end
end)

AddEventHandler('playerDropped', function()
    if removeSpeakersOwnedBy(source) then
        TriggerClientEvent('vicewaves:syncSpeakers', -1, portableSpeakers)
    end
end)

RegisterCommand('clubstation', function(src, args)
    if not isPlayerAdmin(src) then
        return
    end
    local clubId = args[1] or 'nine1nine'
    local stationId = args[2]
    if stationId and SetClubStation(clubId, stationId) then
        print(('[ViceWaves] Club %s switched to %s'):format(clubId, stationId))
    end
end, false)

RegisterCommand('clubplay', function(src, args)
    if not isPlayerAdmin(src) then
        return
    end
    local clubId = args[1] or 'nine1nine'
    local stationId = args[2]
    local trackQuery = table.concat(args, ' ', 3)
    if trackQuery ~= '' and PlayClubTrack(clubId, stationId, trackQuery) then
        print(('[ViceWaves] Club %s playing "%s" synced for all players'):format(clubId, trackQuery))
    end
end, false)

RegisterCommand('clubskip', function(src, args)
    if not isPlayerAdmin(src) then
        return
    end
    local clubId = args[1] or 'nine1nine'
    local club = clubStates[clubId]
    if not club then
        return
    end
    local clock = stationClocks[club.station_id]
    if clock then
        clock.startedAt = nowSecs() - clock.duration - 1
        advanceStationClock(club.station_id)
        TriggerClientEvent('vicewaves:syncClock', -1, club.station_id, clock, nowSecs())
    end
end, false)

initMasterState()

CreateThread(function()
    while true do
        Wait(Config.SyncIntervalMs)
        TriggerClientEvent('vicewaves:syncSnapshot', -1, GetSyncSnapshot())
    end
end)
