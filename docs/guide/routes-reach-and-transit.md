# Offline directions, reach areas and transit departures

Walking, cycling, driving and public transit routing run completely offline once you have downloaded the map or timetable data for your region.

## Offline walking, cycling and driving (`Ctrl+D`)

1. Press `Ctrl+D` to open **Directions**.
2. If you do not have street data for your region yet, pick a region from **Geofabrik** and click **Show size** before deciding to download (ranging from ~1 MB for Monaco to ~2 GB for Poland, stored in the app data `regions` folder). You can also point GISCraft at any `.osm.pbf` file you already have.
3. The first route in a new region prepares the street graph (~1 minute); every route after that is instant.

## How far can I get (`Ctrl+R`)

Press `Ctrl+R` to compute reachable isochrone polygons for one or more travel times (1 to 120 minutes) on foot, by bike, by car or by train/bus, rendered with one color per time band on the `reach` layer.

## Departures nearby and GTFS transit (`Ctrl+Shift+D`)

- Press `Ctrl+Shift+D` to see upcoming trains and buses within 300 m to 1 km that you can still catch on foot.
- Open **Departures nearby -> Timetable -> Download** to fetch a current GTFS timetable (built-in downloaders for Vienna and Tokyo Toei; live delay data currently covers Vienna).

## Locate Me (`Ctrl+L`) and Follow Me (`Ctrl+Shift+L`)

- **`Ctrl+L`**: asks Windows Location Services (GPS, Wi-Fi, cell or IP) for your position and draws a blue dot with an accuracy circle.
- **`Ctrl+Shift+L`**: refreshes your position every 10 seconds, keeps you centered, and along an active route shows remaining distance/time plus "Off route" (>50 m) and "Arrived".
