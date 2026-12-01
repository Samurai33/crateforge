import type { SmartRules } from '../../bindings';

/** Starter smartlists (PL-08). Rules with an empty value are completed in the editor. */
export const TEMPLATES: { id: string; rules: SmartRules }[] = [
  {
    id: 'bestOfTag',
    rules: {
      match: 'all',
      rules: [
        { kind: 'rule', field: 'tag', op: 'has_any', values: [] },
        { kind: 'rule', field: 'rating', op: 'ge', values: ['5'] },
      ],
      limit: null,
    },
  },
  {
    id: 'mixesWith',
    rules: {
      match: 'all',
      rules: [
        { kind: 'rule', field: 'key', op: 'compatible_with', values: [''] },
        { kind: 'rule', field: 'bpm', op: 'between', values: ['120', '128'] },
      ],
      limit: null,
    },
  },
  {
    id: 'recentlyAdded',
    rules: {
      match: 'all',
      rules: [{ kind: 'rule', field: 'date_added', op: 'in_last_days', values: ['30'] }],
      limit: null,
    },
  },
  {
    id: 'mostPlayed',
    rules: {
      match: 'all',
      rules: [{ kind: 'rule', field: 'play_count', op: 'gt', values: ['0'] }],
      limit: { count: 50, by: 'play_count', descending: true },
    },
  },
  {
    id: 'neverPlayed',
    rules: {
      match: 'all',
      rules: [{ kind: 'rule', field: 'last_played', op: 'is_empty', values: [] }],
      limit: null,
    },
  },
  {
    id: 'missingFiles',
    rules: {
      match: 'all',
      rules: [{ kind: 'rule', field: 'missing', op: 'is_true', values: [] }],
      limit: null,
    },
  },
];
