import type { CheckReport as Report, Issue } from '../../shared/types.ts';
import { Icon } from '../ui/Icon.tsx';

function Line({ issue, kind }: { issue: Issue; kind: 'error' | 'warning' }) {
  return (
    <li className={`tb-check-report__item tb-check-report__item--${kind}`}>
      <Icon name="warning" size="sm" />
      <span>
        {issue.message}
        <span className="tb-check-report__line"> · line {issue.line}</span>
      </span>
    </li>
  );
}

/**
 * What the upload check found: errors block saving, warnings don't (apps spec §4).
 * With a `note`, the report is about code that isn't being saved.
 */
export function CheckReport({ report, note }: { report: Report; note?: string }) {
  return (
    <div className="tb-check-report" role="status">
      {report.ok ? (
        <p className="tb-check-report__ok">
          <Icon name="check" size="sm" />
          {report.summary || 'No problems found.'}
        </p>
      ) : (
        <p className="tb-check-report__bad">
          {report.errors.length} problem{report.errors.length === 1 ? '' : 's'}{note ? '.' : ' to fix before saving.'}
        </p>
      )}
      {note && <p className="tb-meta">{note}</p>}
      {(report.errors.length > 0 || report.warnings.length > 0) && (
        <ul className="tb-check-report__list">
          {report.errors.map((e, i) => <Line key={`e${i}`} issue={e} kind="error" />)}
          {report.warnings.map((w, i) => <Line key={`w${i}`} issue={w} kind="warning" />)}
        </ul>
      )}
      {report.ok && report.warnings.length > 0 && <p className="tb-meta">Saving still works.</p>}
    </div>
  );
}
