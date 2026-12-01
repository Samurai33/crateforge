import { useQuery, useQueryClient } from '@tanstack/react-query';
import type { TFunction } from 'i18next';
import { useCallback, useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import {
  commands,
  type ListKind,
  type ListNode_Serialize as ListNode,
  type SmartNode,
  type SmartRule,
  type SmartRules,
} from '../../bindings';
import { toApiError } from '../../lib/api';

export type { ListNode };

/** A list with its children, for the sidebar tree. */
export interface TreeNode extends ListNode {
  id: number;
  children: TreeNode[];
}

/** Live lists, flat in tree order (parents first). */
export function useLists() {
  return useQuery({ queryKey: ['lists'], queryFn: () => commands.listsTree() });
}

/** Flat tree-ordered nodes → nested tree. */
export function buildTree(flat: ListNode[]): TreeNode[] {
  const byId = new Map<number, TreeNode>();
  const roots: TreeNode[] = [];
  for (const node of flat) {
    if (node.id === null) {
      continue;
    }
    const tree: TreeNode = { ...node, id: node.id, children: [] };
    byId.set(node.id, tree);
    const parent = node.parent === null ? undefined : byId.get(node.parent);
    if (parent) {
      parent.children.push(tree);
    } else {
      roots.push(tree);
    }
  }
  return roots;
}

/** Keeps lists whose name contains `query` (case-insensitive) and the folders leading to them. */
export function filterTree(nodes: TreeNode[], query: string): TreeNode[] {
  const q = query.trim().toLocaleLowerCase();
  if (q === '') {
    return nodes;
  }
  const out: TreeNode[] = [];
  for (const n of nodes) {
    const children = filterTree(n.children, q);
    if (n.name.toLocaleLowerCase().includes(q) || children.length > 0) {
      out.push({ ...n, children });
    }
  }
  return out;
}

/** "Folder / Sub / Playlist" for menus that list playlists flat. */
export function listPaths(flat: ListNode[]): Map<number, string> {
  const byId = new Map(flat.filter((n) => n.id !== null).map((n) => [n.id as number, n]));
  const paths = new Map<number, string>();
  for (const n of flat) {
    if (n.id === null) {
      continue;
    }
    const parts = [n.name];
    let up = n.parent === null ? undefined : byId.get(n.parent);
    for (let guard = 0; up && guard < 32; guard++) {
      parts.unshift(up.name);
      up = up.parent === null ? undefined : byId.get(up.parent);
    }
    paths.set(n.id, parts.join(' / '));
  }
  return paths;
}

/**
 * Runs a list change: refreshes the tree and the grid, announces `done`, and shows errors in the
 * visible error bar. Resolves to the command's value, or `undefined` if it failed.
 */
export function useListAction() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  return useCallback(
    async <T>(run: () => Promise<T>, done?: string): Promise<T | undefined> => {
      try {
        const value = await run();
        void queryClient.invalidateQueries({ queryKey: ['lists'] });
        void queryClient.invalidateQueries({ queryKey: ['listsDeleted'] });
        void queryClient.invalidateQueries({ queryKey: ['track'] });
        useUi.getState().bumpLibrary();
        if (done) {
          useUi.getState().setStatus(done);
        }
        return value;
      } catch (e) {
        const err = toApiError(e);
        useUi
          .getState()
          .setError(
            err.code === 'invalid_input'
              ? t('lists.invalid', { reason: err.message })
              : t(`errors.${err.code}`),
          );
        return undefined;
      }
    },
    [queryClient, t],
  );
}

/** Creates a list (and, for a smartlist, optionally saves rules); selects it. */
export function useCreateList() {
  const action = useListAction();
  const { t } = useTranslation();
  return useCallback(
    async (kind: ListKind, name: string, parent: number | null, rules?: SmartRules) => {
      const id = await action(
        async () => {
          const created = await commands.listCreate(parent, name, kind);
          if (rules && created !== null) {
            await commands.listSetRules(created, rules);
          }
          return created;
        },
        t('lists.created', { name }),
      );
      if (typeof id === 'number' && kind !== 'folder') {
        useUi.getState().setList(id);
      }
      return id ?? undefined;
    },
    [action, t],
  );
}

/** Display names for ids used in rules. */
export interface Names {
  lists: Map<number, string>;
  tags: Map<number, string>;
}

/** Short text chips summarizing a smartlist's top-level rules ("BPM 120–128", "Key ≈ 8A"). */
export function useRuleChips(rules: SmartRules | null, names: Names): string[] {
  const { t } = useTranslation();
  return useMemo(() => {
    if (!rules) {
      return [];
    }
    const chip = (node: SmartNode): string =>
      node.kind === 'group'
        ? t('smart.chipGroup', { count: node.rules.length })
        : ruleText(node as SmartRule & { kind: 'rule' }, t, names);
    return rules.rules.slice(0, 3).map(chip);
  }, [rules, t, names]);
}

function ruleText(rule: SmartRule, t: TFunction, names: Names): string {
  const field = t(`smart.fields.${rule.field}`);
  const raw = rule.values ?? [];
  const values =
    rule.field === 'playlist'
      ? raw.map((v) => names.lists.get(Number(v)) ?? v)
      : rule.field === 'tag'
        ? raw.map((v) => names.tags.get(Number(v)) ?? v)
        : rule.field === 'color'
          ? raw.map((v) => t(`colors.${v}`, { defaultValue: v }))
          : raw;
  return t(`smart.chip.${rule.op}`, {
    field,
    a: values[0] ?? '',
    b: values[1] ?? '',
    values: values.join(', '),
  });
}
