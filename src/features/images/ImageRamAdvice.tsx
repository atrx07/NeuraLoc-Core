import type { ImagePreflight } from "../../types/domain";
import { formatMemory } from "../../utils/format";

export function ImageRamAdvice({ report, width, height, allowRecheck = false }: {
  report: ImagePreflight;
  width: number;
  height: number;
  allowRecheck?: boolean;
}) {
  if (report.fit !== "not_recommended") return null;
  const smaller = report.smallerSize;
  const gap = (bytes: number) => formatMemory(bytes + report.reservedRamBytes - report.availableRamBytes);
  const fits = smaller && smaller.estimatedRamBytes <= report.usableRamBytes;
  const label = smaller && `${smaller.width} × ${smaller.height}`;
  const changedRatio = smaller && smaller.width * height !== smaller.height * width;

  return <div className="image-ram-advice">
    <div>
      <strong>Generation needs about {gap(report.estimatedRamBytes)} more free RAM.</strong>
      {smaller && (fits ? <p>
        {label} would use about {formatMemory(smaller.estimatedRamBytes)} and fit the current RAM budget.
        {changedRatio && " This changes the aspect ratio."}
      </p> : <p>Even at {label}, you would still need about {gap(smaller.estimatedRamBytes)} more free RAM.</p>)}
      {!smaller && width === 256 && height === 256 && <p>This is the smallest supported size. Free memory and check again.</p>}
    </div>
    {allowRecheck && fits && <button className="secondary-button" type="submit" value="smaller">
      Try {label} and recheck
    </button>}
  </div>;
}
