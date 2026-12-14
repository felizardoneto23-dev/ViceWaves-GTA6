-- Client-side spatial evaluator and server sync bridge for VI:MP + ViceWaves.

local serverTimeOffset = 0
local stationClocks = {}
local clubStates = {}
local vehicleRadios = {}
local portableSpeakers = {}

local activeSource = nil -- { kind, key, stationId, trackKey, acousticMode, gain, pan, muffle, reverb }
local lastTrackResyncAt = 0

local function clamp(x, lo, hi)
    if x < lo then return lo end
    if x > hi then return hi end
    return x
end

local function localNowSecs()
    if type(os) == 'table' and type(os.time) == 'function' then
        return os.time()
    end
    return math.floor((GetGameTimer() or 0) / 1000)
end

local function serverNowSecs()
    return localNowSecs() + serverTimeOffset
end

-- Sends a ViceWaves JSON command table to the local audio plugin / bridge.
-- VI:MP admins can either subscribe to `Config.Bridge.CommandEvent` or wire `ViceWavesNativeSend`.
local function BridgeSend(cmd)
    if Config.Bridge.Mode == 'auto' and type(ViceWavesNativeSend) == 'function' then
        pcall(ViceWavesNativeSend, cmd)
        return
    end
    TriggerEvent(Config.Bridge.CommandEvent, cmd)
end

local function computeSpatial3D(sx, sy, sz, px, py, pz, fullRadius, maxRange, maxMuffle)
    local dx = sx - px
    local dy = sy - py
    local dz = sz - pz
    local dist = math.sqrt(dx * dx + dy * dy + dz * dz)
    if dist <= fullRadius then
        return dist, 1.0, 0.0, 0.0
    end
    if dist >= maxRange then
        return dist, 0.0, 0.0, maxMuffle
    end

    local norm = clamp((dist - fullRadius) / math.max(1.0, maxRange - fullRadius), 0.0, 1.0)
    local gain = (1.0 - norm) ^ 1.55
    local muffle = clamp(norm * maxMuffle, 0.0, 0.90)
    local pan = 0.0

    local camRot = GetGameplayCamRot(2)
    if camRot then
        local yawRad = math.rad(camRot.z or 0.0)
        local horiz = math.sqrt(dx * dx + dy * dy)
        if horiz > 0.35 then
            local rightX = math.cos(yawRad)
            local rightY = math.sin(yawRad)
            local rawPan = (dx * rightX + dy * rightY) / horiz
            pan = clamp(rawPan * 0.88, -0.92, 0.92)
        end
    end

    return dist, gain, pan, muffle
end

local function expectedStationElapsed(stationId)
    local clock = stationClocks[stationId]
    if not clock then
        return nil, 0.0
    end
    local elapsed = math.max(0.0, serverNowSecs() - (clock.startedAt or serverNowSecs()))
    local trackName = clock.pinnedTrack or clock.trackFile or ''
    if clock.duration and clock.duration > 0 then
        elapsed = elapsed % clock.duration
    end
    return trackName, elapsed
end

local function applySyncedSource(kind, key, stationId, acousticMode, gain, pan, muffle, reverb)
    local trackName, elapsed = expectedStationElapsed(stationId)
    local trackKey = ('%s|%s'):format(stationId, trackName or '')
    local nowMs = GetGameTimer() or 0

    local switchedSource = (not activeSource) or activeSource.key ~= key or activeSource.stationId ~= stationId
    local switchedTrack = (not activeSource) or activeSource.trackKey ~= trackKey

    if switchedSource or switchedTrack then
        if trackName and trackName ~= '' then
            BridgeSend({
                action = 'play_track',
                station = stationId,
                track_query = trackName,
                start_secs = elapsed,
            })
        else
            BridgeSend({
                action = 'select',
                station = stationId,
                toggle = false,
            })
        end
        lastTrackResyncAt = nowMs
    elseif (nowMs - lastTrackResyncAt) >= (Config.SyncIntervalMs + 1000) and activeSource.expectedElapsed then
        -- Periodic drift check against server clock
        local drift = math.abs(elapsed - activeSource.expectedElapsed)
        if drift > Config.DriftResyncSecs and trackName and trackName ~= '' then
            BridgeSend({
                action = 'play_track',
                station = stationId,
                track_query = trackName,
                start_secs = elapsed,
            })
            lastTrackResyncAt = nowMs
        end
    end

    BridgeSend({
        action = 'set_duck',
        factor = gain,
        pan = pan,
        muffle = muffle,
        acoustic_mode = acousticMode,
        reverb = reverb,
        auto_pause = false,
        game_paused = false,
        car_only = true,
    })

    activeSource = {
        kind = kind,
        key = key,
        stationId = stationId,
        trackKey = trackKey,
        expectedElapsed = elapsed,
        acousticMode = acousticMode,
        gain = gain,
        pan = pan,
        muffle = muffle,
        reverb = reverb,
    }
end

local function stopSyncedSource()
    if not activeSource then
        return
    end
    BridgeSend({
        action = 'set_duck',
        factor = 0.0,
        pan = 0.0,
        muffle = 0.0,
        acoustic_mode = 0,
        reverb = 0.0,
        auto_pause = true,
        game_paused = false,
        car_only = true,
    })
    BridgeSend({ action = 'stop' })
    activeSource = nil
end

local function evaluateClosestSource()
    local ped = PlayerPedId()
    if not ped or ped == 0 then
        stopSyncedSource()
        return
    end

    local coords = GetEntityCoords(ped)
    if not coords then
        return
    end
    local px, py, pz = coords.x, coords.y, coords.z
    local curInterior = GetInteriorFromEntity(ped) or 0
    local veh = GetVehiclePedIsIn(ped, false)

    -- 1. Inside a vehicle with synced server station -> Mode 0 (CarCabin)
    if veh and veh ~= 0 and NetworkGetEntityIsNetworked(veh) then
        local netId = NetworkGetNetworkIdFromEntity(veh)
        local vr = vehicleRadios[netId]
        if vr and vr.stationId then
            applySyncedSource('vehicle', 'veh:' .. tostring(netId), vr.stationId, 0, 1.0, 0.0, 0.0, 0.0)
            return
        end
    end

    -- 2. Nightclub / Venue 3D Zone -> Mode 1 (ClubPA)
    local bestClub, bestClubDist, clubOutside = nil, 999999.0, false
    for clubId, c in pairs(clubStates) do
        local dx, dy, dz = px - c.x, py - c.y, pz - c.z
        local d = math.sqrt(dx * dx + dy * dy + dz * dz)
        local cRange = c.range or 54.0
        local cDoor = c.door_range or 22.0
        local sameInt = (c.interior_id > 0 and curInterior == c.interior_id and d <= cRange)
        local outdoor = (c.interior_id == 0 and d <= 38.0)
        local nearDoor = (c.interior_id > 0 and curInterior == 0 and d <= cDoor)
        if (sameInt or outdoor or nearDoor) and d < bestClubDist then
            bestClub = c
            bestClub.id = clubId
            bestClubDist = d
            clubOutside = nearDoor
        end
    end
    if bestClub then
        local d, gVal, pVal, mVal = computeSpatial3D(
            bestClub.x, bestClub.y, bestClub.z, px, py, pz,
            14.0, bestClub.range or 54.0, 0.80
        )
        local panScale = clamp((d - 3.5) / 18.0, 0.14, 0.42)
        local gain = clamp(math.max(0.30, gVal) * 1.42, 0.30, 1.48)
        local pan = pVal * panScale
        local muffle = mVal * 0.75
        local reverb = bestClub.reverb or 0.25
        if clubOutside then
            gain = math.max(0.14, gVal) * 0.52
            pan = pVal * 0.72
            muffle = clamp(muffle + 0.52, 0.48, 0.94)
            reverb = 0.04
        end
        applySyncedSource('club', 'club:' .. tostring(bestClub.id), bestClub.station_id, 1, gain, pan, muffle, reverb)
        return
    end

    -- 3. Synced Portable 3D Speakers -> Mode 2 (SmallSpeaker)
    local bestSp, bestSpDist = nil, Config.SpeakerRange
    for spId, sp in pairs(portableSpeakers) do
        local dx, dy, dz = px - sp.x, py - sp.y, pz - sp.z
        local d = math.sqrt(dx * dx + dy * dy + dz * dz)
        if d < bestSpDist then
            bestSp = sp
            bestSp.id = spId
            bestSpDist = d
        end
    end
    if bestSp then
        local _d, gVal, pVal, mVal = computeSpatial3D(
            bestSp.x, bestSp.y, bestSp.z, px, py, pz,
            1.8, Config.SpeakerRange, 0.72
        )
        local gain = gVal * 0.85
        local muffle = mVal
        if (bestSp.interior_id or 0) ~= curInterior then
            gain = gain * 0.52
            muffle = clamp(muffle + 0.30, 0.0, 0.94)
        end
        if gain > 0.01 then
            applySyncedSource('speaker', 'sp:' .. tostring(bestSp.id), bestSp.station_id, 2, gain, pVal, muffle, 0.0)
            return
        end
    end

    -- 4. Parked Vehicles Exterior 3D Bleed -> Mode 0 muffled
    local bestVehNet, bestVehCoords, bestVehDist, bestVehStation = nil, nil, Config.VehicleExteriorRange, nil
    for netId, vr in pairs(vehicleRadios) do
        if vr and vr.stationId and NetworkDoesEntityExistWithNetworkId(netId) then
            local ent = NetToVeh(netId)
            if ent and ent ~= 0 and DoesEntityExist(ent) then
                local vc = GetEntityCoords(ent)
                if vc then
                    local dx, dy, dz = px - vc.x, py - vc.y, pz - vc.z
                    local d = math.sqrt(dx * dx + dy * dy + dz * dz)
                    if d < bestVehDist then
                        bestVehNet = netId
                        bestVehCoords = vc
                        bestVehDist = d
                        bestVehStation = vr.stationId
                    end
                end
            end
        end
    end
    if bestVehNet and bestVehCoords and bestVehStation then
        local _d, gVal, pVal, mVal = computeSpatial3D(
            bestVehCoords.x, bestVehCoords.y, bestVehCoords.z, px, py, pz,
            1.8, Config.VehicleExteriorRange, 0.85
        )
        local gain = gVal * 0.42
        local muffle = clamp(mVal + 0.38, 0.38, 0.92)
        if gain > 0.01 then
            applySyncedSource('veh_ext', 'veh:' .. tostring(bestVehNet), bestVehStation, 0, gain, pVal, muffle, 0.0)
            return
        end
    end

    stopSyncedSource()
end

RegisterNetEvent('vicewaves:syncSnapshot', function(snap)
    if type(snap) ~= 'table' then return end
    if type(snap.serverTime) == 'number' then
        serverTimeOffset = snap.serverTime - localNowSecs()
    end
    stationClocks = snap.clocks or stationClocks
    clubStates = snap.clubs or clubStates
    vehicleRadios = snap.vehicles or vehicleRadios
    portableSpeakers = snap.speakers or portableSpeakers
end)

RegisterNetEvent('vicewaves:syncClub', function(clubId, clubData)
    clubStates[clubId] = clubData
end)

RegisterNetEvent('vicewaves:syncClock', function(stationId, clock, srvTime)
    if type(srvTime) == 'number' then
        serverTimeOffset = srvTime - localNowSecs()
    end
    stationClocks[stationId] = clock
end)

RegisterNetEvent('vicewaves:syncVehicle', function(vehNetId, data)
    vehicleRadios[vehNetId] = data
end)

RegisterNetEvent('vicewaves:syncSpeakers', function(speakers)
    portableSpeakers = speakers or {}
end)

function SetVehicleStation(stationId)
    local ped = PlayerPedId()
    local veh = ped and GetVehiclePedIsIn(ped, false) or 0
    if not veh or veh == 0 or not NetworkGetEntityIsNetworked(veh) then
        return false
    end
    local netId = NetworkGetNetworkIdFromEntity(veh)
    TriggerServerEvent('vicewaves:setVehicleStation', netId, stationId)
    return true
end

function PlaceSpeaker(stationId)
    local ped = PlayerPedId()
    local coords = ped and GetEntityCoords(ped)
    if not coords then
        return false
    end
    local interiorId = GetInteriorFromEntity(ped) or 0
    TriggerServerEvent('vicewaves:placeSpeaker', { x = coords.x, y = coords.y, z = coords.z }, interiorId, stationId)
    return true
end

function RemoveSpeaker()
    TriggerServerEvent('vicewaves:removeSpeaker')
end

function GetActiveSource()
    return activeSource
end

exports('SetVehicleStation', SetVehicleStation)
exports('PlaceSpeaker', PlaceSpeaker)
exports('RemoveSpeaker', RemoveSpeaker)
exports('GetActiveSource', GetActiveSource)

RegisterCommand('vwradio', function(_, args)
    SetVehicleStation(args[1] or '')
end, false)

RegisterCommand('caixinha', function(_, args)
    PlaceSpeaker(args[1] or '09_Balada_VIP')
end, false)

RegisterCommand('tirarcaixinha', function()
    RemoveSpeaker()
end, false)

CreateThread(function()
    Wait(1000)
    TriggerServerEvent('vicewaves:requestSync')
    while true do
        Wait(100)
        evaluateClosestSource()
    end
end)
