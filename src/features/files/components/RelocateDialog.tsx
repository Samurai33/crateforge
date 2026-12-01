import { useQuery } from '@tanstack/react-query';
import { Check } from 'lucide-react';
import { useEffect, useState } from 'react';
import {
  Button,
  Checkbox,
  Dialog,
  GridList,
  GridListItem,
  Heading,
  ListLayout,
  Modal,
  ModalOverlay,
  type Selection,
  Virtualizer,
} from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../../app/store';
import { commands, type RelocateItem_Serialize as RelocateItem } from '../../../bindings';
import { toApiError } from '../../../lib/api';
import { formatCount } from '../../../lib/format';

/** Three lines of text + padding, in rem so rows grow with the user's text size. */
const ROW_REM = 4;
const btn =
  'min-h-8 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';

/** Review Relocate matches before anything changes (LIB-08). Name+size matches start selected. */
export function RelocateDialog() {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const open = useUi((s) => s.dialog === 'relocate');
  const setDialog = useUi((s) => s.setDialog);
  const setStatus = useUi((s) => s.setStatus);
  const setRelocateReady = useUi((s) => s.setRelocateReady);
  const rowHeight = ROW_REM * Number.parseFloat(getComputedStyle(document.documentElement).fontSize || '16');
  const plan = useQuery({
    queryKey: ['relocatePlan'],
    queryFn: () => commands.libraryRelocatePlan(),
    enabled: open,
    staleTime: 0,
    gcTime: 0,
  });
  const items = plan.data ?? [];
  const [selected, setSelected] = useState<Set<number>>(new Set());

  // Each new plan starts with the confident matches selected.
  useEffect(() => {
    setSelected(new Set((plan.data ?? []).filter((i) => i.exact).map((i) => i.trackId ?? -1)));
  }, [plan.data]);

  const onSelectionChange = (keys: Selection) => {
    setSelected(keys === 'all' ? new Set(items.map((i) => i.trackId ?? -1)) : new Set(keys as Set<number>));
  };

  const apply = () => {
    const ids = [...selected];
    commands.libraryRelocateApply(ids).then(
      () => {
        setStatus(t('relocate.applying', { count: ids.length, formatted: formatCount(ids.length, locale) }));
        setRelocateReady(items.length - ids.length);
        setDialog(null);
      },
      (e) => setStatus(t(`errors.${toApiError(e).code}`)),
    );
  };

  return (
    <ModalOverlay
      isOpen={open}
      onOpenChange={(o) => !o && setDialog(null)}
      isDismissable
      className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-6"
    >
      <Modal className="flex max-h-full w-full max-w-3xl flex-col overflow-y-auto rounded-lg border border-border-strong bg-surface-raised shadow-xl">
        <Dialog className="flex min-h-0 flex-col gap-3 p-4 outline-none">
          <Heading slot="title" className="font-semibold text-base">
            {t('relocate.title')}
          </Heading>
          <p className="text-fg-muted">{t('relocate.intro')}</p>
          {plan.isPending ? (
            <p className="text-fg-muted">{t('app.loading')}</p>
          ) : (
            <div className="h-[min(50vh,32rem)] min-h-24 shrink overflow-hidden rounded-md border border-border">
              <Virtualizer layout={ListLayout} layoutOptions={{ rowHeight }}>
                <GridList
                  aria-label={t('relocate.listLabel')}
                  items={items}
                  selectionMode="multiple"
                  selectedKeys={selected}
                  onSelectionChange={onSelectionChange}
                  className="h-full overflow-auto outline-none"
                >
                  {(item) => <Row item={item} />}
                </GridList>
              </Virtualizer>
            </div>
          )}
          <div className="flex justify-end gap-2">
            <Button slot="close" className={btn}>
              {t('relocate.cancel')}
            </Button>
            <Button
              onPress={apply}
              isDisabled={selected.size === 0}
              className="min-h-8 rounded-md bg-accent px-3 font-semibold text-accent-contrast outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[focus-visible]:outline-offset-2 data-[disabled]:opacity-50"
            >
              {selected.size === 0
                ? t('relocate.applyNone')
                : t('relocate.apply', {
                    count: selected.size,
                    formatted: formatCount(selected.size, locale),
                  })}
            </Button>
          </div>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}

function Row({ item }: { item: RelocateItem }) {
  const { t } = useTranslation();
  const name =
    item.title && item.artist
      ? t('relocate.titleArtist', { title: item.title, artist: item.artist })
      : (item.title ?? item.artist ?? '');
  return (
    <GridListItem
      id={item.trackId ?? -1}
      textValue={name || item.newPath}
      className="group flex items-center gap-3 border-border border-b px-3 outline-none data-[selected]:bg-selection data-[selected]:text-selection-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[focus-visible]:-outline-offset-2"
    >
      <Checkbox
        slot="selection"
        className="group flex h-4 w-4 shrink-0 items-center justify-center rounded-sm border border-border-strong data-[selected]:bg-accent data-[selected]:text-accent-contrast"
      >
        <Check aria-hidden="true" size={12} className="invisible group-data-[selected]:visible" />
      </Checkbox>
      <div className="min-w-0 flex-1">
        <p className="flex items-center gap-2 truncate font-semibold">
          <span className="truncate">{name || t('inspector.none')}</span>
          {!item.exact && (
            <span className="shrink-0 rounded-sm border border-border-strong px-1 font-normal text-xs">
              {t('relocate.nameOnly')}
            </span>
          )}
        </p>
        <p
          className="truncate text-fg-muted text-xs group-data-[selected]:text-selection-fg"
          title={item.oldPath}
        >
          {t('relocate.fromPath', { path: item.oldPath })}
        </p>
        <p className="truncate text-xs" title={item.newPath}>
          {t('relocate.toPath', { path: item.newPath })}
        </p>
      </div>
    </GridListItem>
  );
}
