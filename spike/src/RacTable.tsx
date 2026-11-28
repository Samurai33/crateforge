import { useState } from 'react';
import type { Selection } from 'react-aria-components';
import { Cell, Column, Row, Table, TableBody, TableHeader, TableLayout, Virtualizer } from 'react-aria-components';
import { COLUMNS, type TrackRow } from './data';

interface Props {
  rows: TrackRow[];
  height: number;
}

/** Variant A: React Aria Components Table + built-in Virtualizer (APG grid semantics for free). */
export function RacTable({ rows, height }: Props) {
  const [selected, setSelected] = useState<Selection>(new Set());
  return (
    <Virtualizer layout={TableLayout} layoutOptions={{ rowHeight: 24, headingHeight: 28 }}>
      <Table
        aria-label="Tracks (React Aria)"
        data-bench-scroller
        selectionMode="multiple"
        selectionBehavior="replace"
        selectedKeys={selected}
        onSelectionChange={setSelected}
        style={{ height, width: '100%', overflow: 'auto' }}
        className="grid"
      >
        <TableHeader columns={COLUMNS}>
          {(col) => (
            <Column id={col.key} isRowHeader={col.key === 'title'} width={col.width} className="th">
              {col.name}
            </Column>
          )}
        </TableHeader>
        <TableBody items={rows}>
          {(row) => (
            <Row id={row.id} columns={COLUMNS} className="tr">
              {(col) => <Cell className="td">{row[col.key]}</Cell>}
            </Row>
          )}
        </TableBody>
      </Table>
    </Virtualizer>
  );
}
