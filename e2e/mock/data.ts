/** Fake library content for the e2e smoke: a few dozen tracks, three duplicate pairs. */

export interface FakeTrack {
  id: number;
  title: string;
  artist: string;
  album: string;
  genre: string;
  bpm: number;
  key: string;
  durationMs: number;
  bitrate: number;
  format: string;
  path: string;
  fileSize: number;
  year: number;
}

const ROOT = '/music/e2e';

function track(
  id: number,
  artist: string,
  title: string,
  genre: string,
  bpm: number,
  key: string,
  extra: Partial<FakeTrack> = {},
): FakeTrack {
  const format = extra.format ?? 'mp3';
  return {
    id,
    title,
    artist,
    album: `${artist} Album`,
    genre,
    bpm,
    key,
    durationMs: 200_000 + id * 1_000,
    bitrate: format === 'flac' ? 1000 : 320,
    format,
    path: `${ROOT}/${artist} - ${title}.${format}`,
    fileSize: 8_000_000 + id * 1000,
    year: 2000 + (id % 20),
    ...extra,
  };
}

/** Pairs (1,2), (3,4), (5,6) are duplicates (same artist and title, different file). */
export function seedTracks(): FakeTrack[] {
  const out: FakeTrack[] = [
    track(1, 'Daft Punk', 'One More Time', 'House', 123, '8A'),
    track(2, 'Daft Punk', 'One More Time', 'House', 123, '8A', {
      format: 'flac',
      path: `${ROOT}/lossless/Daft Punk - One More Time.flac`,
    }),
    track(3, 'Kraftwerk', 'Autobahn', 'Electro', 100, '5A'),
    track(4, 'Kraftwerk', 'Autobahn', 'Electro', 100, '5A', {
      bitrate: 128,
      path: `${ROOT}/old/Kraftwerk - Autobahn.mp3`,
    }),
    track(5, 'Moderat', 'Bad Kingdom', 'Techno', 122, '3A'),
    track(6, 'Moderat', 'Bad Kingdom', 'Techno', 122, '3A', {
      path: `${ROOT}/copy/Moderat - Bad Kingdom.mp3`,
    }),
    track(7, 'Zebra Katz', 'Ima Read', 'Hip Hop', 90, '10B'),
  ];
  const artists = ['Bonobo', 'Jamie xx', 'Four Tet', 'Caribou', 'Floating Points', 'Burial'];
  const genres = ['House', 'Techno', 'Electro', 'Ambient', 'Garage'];
  for (let id = 8; id <= 36; id += 1) {
    const artist = artists[id % artists.length] ?? 'Unknown';
    out.push(
      track(
        id,
        artist,
        `Track Number ${id}`,
        genres[id % genres.length] ?? 'House',
        110 + (id % 30),
        `${(id % 12) + 1}A`,
      ),
    );
  }
  return out;
}
