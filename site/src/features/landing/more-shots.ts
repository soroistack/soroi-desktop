import type { Screenshot } from "./apps";

import beaconCalculator from "~/assets/screenshots/more/beacon-calculator.webp";
import beaconClaude from "~/assets/screenshots/more/beacon-claude.webp";
import beaconClipboard from "~/assets/screenshots/more/beacon-clipboard.webp";
import burrowDawn from "~/assets/screenshots/more/burrow-dawn.webp";
import burrowInside from "~/assets/screenshots/more/burrow-inside.webp";
import burrowPicker from "~/assets/screenshots/more/burrow-picker.webp";
import burrowSearch from "~/assets/screenshots/more/burrow-search.webp";
import dayglassCalendars from "~/assets/screenshots/more/dayglass-calendars.webp";
import dayglassWindow from "~/assets/screenshots/more/dayglass-window.webp";
import earshotDawn from "~/assets/screenshots/more/earshot-dawn.webp";
import earshotProfiles from "~/assets/screenshots/more/earshot-profiles.webp";
import headroomZoom from "~/assets/screenshots/more/headroom-zoom.webp";
import jukeboxMix from "~/assets/screenshots/more/jukebox-mix.webp";
import jukeboxNow from "~/assets/screenshots/more/jukebox-now.webp";
import lookoutTree from "~/assets/screenshots/more/lookout-tree.webp";
import matineeStart from "~/assets/screenshots/more/matinee-start.webp";
import matineeTracks from "~/assets/screenshots/more/matinee-tracks.webp";
import pinholeDetails from "~/assets/screenshots/more/pinhole-details.webp";
import roundtripEndpoint from "~/assets/screenshots/more/roundtrip-endpoint.webp";
import roundtripFlowDawn from "~/assets/screenshots/more/roundtrip-flow-dawn.webp";
import rovePage from "~/assets/screenshots/more/rove-page.webp";
import roveSettings from "~/assets/screenshots/more/rove-settings.webp";
import twofoldGame from "~/assets/screenshots/more/twofold-game.webp";
import twofoldPoster from "~/assets/screenshots/more/twofold-poster.webp";
import upkeepConfirm from "~/assets/screenshots/more/upkeep-confirm.webp";
import upkeepPackage from "~/assets/screenshots/more/upkeep-package.webp";
import viewfinderRecord from "~/assets/screenshots/more/viewfinder-record.webp";
import viewfinderSelect from "~/assets/screenshots/more/viewfinder-select.webp";
import viewfinderTrim from "~/assets/screenshots/more/viewfinder-trim.webp";

// Screenshots that only the app's own page shows, after the main one.
export const MORE_SHOTS: Record<string, Screenshot[]> = {
  beacon: [
    { src: beaconCalculator, alt: "Beacon: the calculator answers while you type", width: 1520, height: 1000 },
    { src: beaconClipboard, alt: "Beacon: the clipboard history with a preview of the copied text", width: 1520, height: 1000 },
    { src: beaconClaude, alt: "Beacon: an answer from Claude with room for a follow-up question", width: 1520, height: 1000 },
  ],
  burrow: [
    { src: burrowSearch, alt: "Burrow: a search by name that finds a folder and five files", width: 1360, height: 860 },
    { src: burrowInside, alt: "Burrow: a search inside files, with the found line in the preview", width: 1360, height: 860 },
    { src: burrowPicker, alt: "Burrow as the file picker of another app, with an image selected", width: 1240, height: 780 },
    { src: burrowDawn, alt: "Burrow in the light theme, with a disk image selected in Downloads", width: 1360, height: 860 },
  ],
  dayglass: [
    { src: dayglassWindow, alt: "Dayglass in a window: a whole month beside the events of one day", width: 1600, height: 1058 },
    { src: dayglassCalendars, alt: "Dayglass: the list of calendars and the field for a new iCal link", width: 800, height: 1400 },
  ],
  earshot: [
    { src: earshotProfiles, alt: "Earshot: the menu of device profiles", width: 1600, height: 1030 },
    { src: earshotDawn, alt: "Earshot in the light theme, moving one app to another output", width: 1600, height: 1030 },
  ],
  headroom: [
    { src: headroomZoom, alt: "Headroom: zoomed into one folder", width: 1360, height: 860 },
  ],
  lookout: [
    { src: lookoutTree, alt: "Lookout: processes as a tree in the light theme, with one selected", width: 1360, height: 860 },
  ],
  jukebox: [
    { src: jukeboxNow, alt: "Jukebox: Now playing with a big cover, the controls and a radio of songs like it", width: 1600, height: 1058 },
    { src: jukeboxMix, alt: "Jukebox: a mix with a score beside each song", width: 1600, height: 1058 },
  ],
  matinee: [
    { src: matineeStart, alt: "Matinee: the start screen with a drop zone and recent files with where each one stopped", width: 1600, height: 971 },
    { src: matineeTracks, alt: "Matinee: the tracks panel with audio and subtitle tracks, delays, size and speed", width: 1600, height: 971 },
  ],
  pinhole: [
    { src: pinholeDetails, alt: "Pinhole: an image with its details in a side panel", width: 1600, height: 1030 },
  ],
  roundtrip: [
    { src: roundtripEndpoint, alt: "Roundtrip: an endpoint with its five cases, all answered as expected, its body and the answer", width: 1600, height: 1000 },
    { src: roundtripFlowDawn, alt: "Roundtrip in the light theme: a flow where the bank declines a card and the next card works", width: 1600, height: 1000 },
  ],
  rove: [
    { src: rovePage, alt: "Rove: a news page with its cookie banner rejected, its ads hidden and the number of blocked files on the toolbar", width: 1280, height: 800 },
    { src: roveSettings, alt: "Rove: the settings with ad blocking, tabs, search engine, password managers and AI apps", width: 1280, height: 800 },
  ],
  twofold: [
    { src: twofoldGame, alt: "Twofold: two builds of a small game running next to each other, with the star to reach marked in both", width: 1600, height: 1000 },
    { src: twofoldPoster, alt: "Twofold: two versions of a poster with boxes around the date and the sun, which it found by itself", width: 1600, height: 1000 },
  ],
  upkeep: [
    { src: upkeepPackage, alt: "Upkeep: the details of one package with its notes", width: 1360, height: 860 },
    { src: upkeepConfirm, alt: "Upkeep: the upgrade dialog with the manual step to do first", width: 1360, height: 860 },
  ],
  viewfinder: [
    { src: viewfinderSelect, alt: "Viewfinder: an area selected on a frozen screen, with its size and actions", width: 1600, height: 938 },
    { src: viewfinderRecord, alt: "Viewfinder: a recording in progress with a timer and a stop button", width: 1600, height: 1000 },
    { src: viewfinderTrim, alt: "Viewfinder: a recording in the trimmer", width: 1600, height: 1074 },
  ],
};
