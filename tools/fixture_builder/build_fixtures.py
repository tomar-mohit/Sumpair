"""Generate synthetic statement fixtures (PDF/CSV) from declarative JSON specs."""

from __future__ import annotations

import argparse
import csv
import io
import json
import sys
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, InvalidOperation
from pathlib import Path
from typing import Any
from xml.sax.saxutils import escape

from reportlab import rl_config
from reportlab.lib import colors
from reportlab.lib.pagesizes import A4
from reportlab.lib.styles import ParagraphStyle, getSampleStyleSheet
from reportlab.lib.units import mm
from reportlab.platypus import Paragraph, SimpleDocTemplate, Spacer, Table, TableStyle

rl_config.invariant = 1

REPO_ROOT = Path(__file__).resolve().parents[2]
SPECS_DIR = REPO_ROOT / "fixtures" / "specs"
FIXTURES_DIR = REPO_ROOT / "fixtures"
CENT = Decimal("0.01")

PDF_TEMPLATES = ("hdfc_savings_pdf", "icici_savings_pdf")
CSV_TEMPLATES = ("generic_csv",)


class SpecError(ValueError):
    pass


@dataclass(frozen=True)
class Statement:
    template: str
    output: Path
    meta: dict[str, Any]
    rows: list[dict[str, Any]]


def parse_money(value: Any, where: str) -> Decimal | None:
    if value is None or value == "":
        return None
    if isinstance(value, (bool, int, float)):
        raise SpecError(f"{where}: amounts must be quoted strings")
    text = str(value).replace(",", "").strip()
    try:
        amount = Decimal(text)
    except InvalidOperation as exc:
        raise SpecError(f"{where}: invalid amount {value!r}") from exc
    if amount != amount.quantize(CENT):
        raise SpecError(f"{where}: more than 2 decimal places: {value!r}")
    return amount.quantize(CENT)


def require_date(value: Any, where: str) -> date:
    try:
        return date.fromisoformat(str(value))
    except ValueError as exc:
        raise SpecError(f"{where}: expected YYYY-MM-DD, got {value!r}") from exc


def require_text(value: Any, where: str) -> str:
    if not isinstance(value, str) or not value.strip():
        raise SpecError(f"{where}: expected non-empty string")
    return value.strip()


def format_date(iso: str) -> str:
    return require_date(iso, "date").strftime("%d/%m/%Y")


def format_indian(amount: Decimal) -> str:
    sign = "-" if amount < 0 else ""
    whole, frac = f"{abs(amount).quantize(CENT):.2f}".split(".")
    if len(whole) > 3:
        head, tail = whole[:-3], whole[-3:]
        groups: list[str] = []
        while len(head) > 2:
            groups.insert(0, head[-2:])
            head = head[:-2]
        if head:
            groups.insert(0, head)
        whole = ",".join(groups + [tail])
    return f"{sign}{whole}.{frac}"


def validate_meta(meta: Any, template: str) -> dict[str, Any]:
    if not isinstance(meta, dict):
        raise SpecError("meta: expected object")
    if template in PDF_TEMPLATES:
        for key in (
            "institution",
            "title",
            "holder",
            "account_masked",
            "ifsc",
            "period_start",
            "period_end",
            "currency",
        ):
            require_text(meta.get(key), f"meta.{key}")
    start = require_date(meta.get("period_start", "2026-01-01"), "meta.period_start")
    end = require_date(meta.get("period_end", "2026-01-31"), "meta.period_end")
    if end < start:
        raise SpecError("meta.period_end: must not be before period_start")
    return meta


def validate_debit_credit_rows(
    meta: dict[str, Any],
    rows: list[Any],
    *,
    debit_key: str,
    credit_key: str,
) -> None:
    opening = parse_money(meta.get("opening_balance"), "meta.opening_balance")
    closing = parse_money(meta.get("closing_balance"), "meta.closing_balance")
    if opening is None or closing is None:
        raise SpecError("meta.opening_balance and meta.closing_balance are required")
    previous = opening
    for index, row in enumerate(rows, start=1):
        where = f"rows[{index}]"
        if not isinstance(row, dict):
            raise SpecError(f"{where}: expected object")
        require_date(row.get("date"), f"{where}.date")
        require_date(row.get("value_date", row.get("date")), f"{where}.value_date")
        debit = parse_money(row.get(debit_key), f"{where}.{debit_key}")
        credit = parse_money(row.get(credit_key), f"{where}.{credit_key}")
        if (debit is None) == (credit is None):
            raise SpecError(f"{where}: set exactly one of {debit_key}/{credit_key}")
        amount = debit if debit is not None else credit
        assert amount is not None
        if amount <= 0:
            raise SpecError(f"{where}: amount must be positive")
        balance = parse_money(row.get("balance"), f"{where}.balance")
        if balance is None:
            raise SpecError(f"{where}.balance is required")
        expected = previous - (debit or Decimal("0")) + (credit or Decimal("0"))
        if expected != balance:
            raise SpecError(
                f"{where}: balance chain broken; expected {expected}, got {balance}"
            )
        previous = balance
    if rows and previous != closing:
        raise SpecError(f"meta.closing_balance: expected {previous}, got {closing}")


def validate_signed_rows(meta: dict[str, Any], rows: list[Any]) -> None:
    opening = parse_money(meta.get("opening_balance"), "meta.opening_balance")
    closing = parse_money(meta.get("closing_balance"), "meta.closing_balance")
    previous = opening
    for index, row in enumerate(rows, start=1):
        where = f"rows[{index}]"
        if not isinstance(row, dict):
            raise SpecError(f"{where}: expected object")
        require_date(row.get("date"), f"{where}.date")
        amount = parse_money(row.get("amount"), f"{where}.amount")
        if amount is None or amount == 0:
            raise SpecError(f"{where}.amount: expected non-zero amount")
        balance = parse_money(row.get("balance"), f"{where}.balance")
        if balance is None:
            raise SpecError(f"{where}.balance is required")
        if previous is not None:
            expected = previous + amount
            if expected != balance:
                raise SpecError(
                    f"{where}: balance chain broken; expected {expected}, got {balance}"
                )
        previous = balance
    if closing is not None and rows and closing != previous:
        raise SpecError(f"meta.closing_balance: expected {previous}, got {closing}")


def validate_rows(template: str, meta: dict[str, Any], rows: Any) -> None:
    if not isinstance(rows, list) or not rows:
        raise SpecError("rows: expected non-empty list")
    if template == "hdfc_savings_pdf":
        for index, row in enumerate(rows, start=1):
            require_text(row.get("narration") if isinstance(row, dict) else None, f"rows[{index}].narration")
            require_text(row.get("ref") if isinstance(row, dict) else None, f"rows[{index}].ref")
        validate_debit_credit_rows(meta, rows, debit_key="withdrawal", credit_key="deposit")
    elif template == "icici_savings_pdf":
        for index, row in enumerate(rows, start=1):
            require_text(row.get("remarks") if isinstance(row, dict) else None, f"rows[{index}].remarks")
        validate_debit_credit_rows(meta, rows, debit_key="withdrawal", credit_key="deposit")
    elif template == "generic_csv":
        for index, row in enumerate(rows, start=1):
            require_text(row.get("description") if isinstance(row, dict) else None, f"rows[{index}].description")
        validate_signed_rows(meta, rows)
    else:
        raise SpecError(f"unknown template {template!r}")


def load_spec(path: Path) -> Statement:
    try:
        spec = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise SpecError(f"{path}: cannot read spec: {exc}") from exc
    if not isinstance(spec, dict):
        raise SpecError(f"{path}: spec must be a JSON object")
    template = spec.get("template")
    if template not in PDF_TEMPLATES + CSV_TEMPLATES:
        raise SpecError(f"{path}: unknown template {template!r}")
    output_raw = spec.get("output")
    if not isinstance(output_raw, str):
        raise SpecError(f"{path}: output must be a repo-relative path")
    output = (REPO_ROOT / output_raw).resolve()
    if FIXTURES_DIR.resolve() not in output.parents:
        raise SpecError(f"{path}: output must live under fixtures/")
    expected_suffix = ".pdf" if template in PDF_TEMPLATES else ".csv"
    if output.suffix != expected_suffix:
        raise SpecError(f"{path}: {template} must write a {expected_suffix} file")
    meta = validate_meta(spec.get("meta"), template)
    rows = spec.get("rows")
    validate_rows(template, meta, rows)
    return Statement(template=template, output=output, meta=meta, rows=rows)


def pdf_style(name: str, **kwargs: Any) -> ParagraphStyle:
    base = getSampleStyleSheet()["BodyText"]
    return ParagraphStyle(f"sumpair_{name}", parent=base, **kwargs)


def pdf_header(story: list[Any], meta: dict[str, Any]) -> None:
    title_style = pdf_style("h1", fontName="Helvetica-Bold", fontSize=14, leading=17, spaceAfter=2)
    sub_style = pdf_style("h2", fontName="Helvetica-Bold", fontSize=10.5, leading=13, textColor=colors.HexColor("#333333"), spaceAfter=8)
    small = pdf_style("small", fontName="Helvetica", fontSize=8.5, leading=11)
    story.append(Paragraph(escape(str(meta["institution"])), title_style))
    story.append(Paragraph(escape(str(meta["title"])), sub_style))
    period = f"{format_date(str(meta['period_start']))} to {format_date(str(meta['period_end']))}"
    opening = format_indian(parse_money(meta.get("opening_balance"), "meta.opening_balance") or Decimal("0"))
    closing = format_indian(parse_money(meta.get("closing_balance"), "meta.closing_balance") or Decimal("0"))
    left = "<br/>".join(
        [
            f"Account Holder: {escape(str(meta['holder']))}",
            f"Account No: {escape(str(meta['account_masked']))}",
            f"IFSC: {escape(str(meta['ifsc']))}",
        ]
    )
    right = "<br/>".join(
        [
            f"Statement Period: {period}",
            f"Currency: {escape(str(meta['currency']))}",
            f"Branch: {escape(str(meta.get('branch', 'SYNTHETIC BRANCH')))}",
        ]
    )
    info = Table(
        [[Paragraph(left, small), Paragraph(right, small)]],
        colWidths=[89 * mm, 85 * mm],
    )
    info.setStyle(
        TableStyle(
            [
                ("VALIGN", (0, 0), (-1, -1), "TOP"),
                ("LEFTPADDING", (0, 0), (-1, -1), 0),
                ("RIGHTPADDING", (0, 0), (-1, -1), 0),
                ("TOPPADDING", (0, 0), (-1, -1), 0),
                ("BOTTOMPADDING", (0, 0), (-1, -1), 0),
            ]
        )
    )
    story.append(info)
    story.append(Spacer(1, 4 * mm))
    story.append(
        Paragraph(
            f"Opening Balance: {opening} &nbsp;&nbsp;|&nbsp;&nbsp; Closing Balance: {closing}",
            small,
        )
    )
    story.append(Spacer(1, 3 * mm))


def build_pdf(story: list[Any], title: str) -> bytes:
    buffer = io.BytesIO()

    def footer(canvas: Any, doc: Any) -> None:
        canvas.saveState()
        canvas.setFont("Helvetica", 7.5)
        canvas.setFillColor(colors.HexColor("#555555"))
        canvas.drawString(
            18 * mm,
            12 * mm,
            "SYNTHETIC STATEMENT - NOT REAL FINANCIAL DATA - generated by Sumpair fixture-builder",
        )
        canvas.drawRightString(A4[0] - 18 * mm, 12 * mm, f"Page {doc.page}")
        canvas.restoreState()

    doc = SimpleDocTemplate(
        buffer,
        pagesize=A4,
        leftMargin=18 * mm,
        rightMargin=18 * mm,
        topMargin=16 * mm,
        bottomMargin=20 * mm,
        title=title,
        author="Sumpair fixture-builder",
        subject="Synthetic statement fixture",
        creator="Sumpair fixture-builder",
    )
    doc.build(story, onFirstPage=footer, onLaterPages=footer)
    return buffer.getvalue()


def render_hdfc(stmt: Statement) -> bytes:
    small = pdf_style("cell", fontName="Helvetica", fontSize=8, leading=10)
    head = pdf_style("head", fontName="Helvetica-Bold", fontSize=8, leading=10)
    story: list[Any] = []
    pdf_header(story, stmt.meta)
    header = [
        "Date",
        "Narration",
        "Chq./Ref.No.",
        "Value Dt",
        "Withdrawal Amt.",
        "Deposit Amt.",
        "Closing Balance",
    ]
    data = [[Paragraph(cell, head) for cell in header]]
    for row in stmt.rows:
        withdrawal = parse_money(row.get("withdrawal"), "withdrawal")
        deposit = parse_money(row.get("deposit"), "deposit")
        balance = parse_money(row.get("balance"), "balance")
        assert balance is not None
        data.append(
            [
                format_date(str(row["date"])),
                Paragraph(escape(str(row["narration"])), small),
                escape(str(row["ref"])),
                format_date(str(row.get("value_date", row["date"]))),
                format_indian(withdrawal) if withdrawal is not None else "",
                format_indian(deposit) if deposit is not None else "",
                format_indian(balance),
            ]
        )
    widths = [18 * mm, 60 * mm, 24 * mm, 18 * mm, 18 * mm, 17 * mm, 19 * mm]
    table = Table(data, colWidths=widths, repeatRows=1)
    table.setStyle(
        TableStyle(
            [
                ("GRID", (0, 0), (-1, -1), 0.4, colors.HexColor("#9A9A9A")),
                ("BACKGROUND", (0, 0), (-1, 0), colors.HexColor("#E8E8E8")),
                ("VALIGN", (0, 0), (-1, -1), "TOP"),
                ("FONTNAME", (0, 1), (-1, -1), "Helvetica"),
                ("FONTSIZE", (0, 1), (-1, -1), 8),
                ("ALIGN", (4, 1), (-1, -1), "RIGHT"),
                ("LEFTPADDING", (0, 0), (-1, -1), 3),
                ("RIGHTPADDING", (0, 0), (-1, -1), 3),
                ("TOPPADDING", (0, 0), (-1, -1), 3),
                ("BOTTOMPADDING", (0, 0), (-1, -1), 3),
            ]
        )
    )
    story.append(table)
    return build_pdf(story, f"{stmt.meta['institution']} - {stmt.meta['title']}")


def render_icici(stmt: Statement) -> bytes:
    small = pdf_style("cell", fontName="Helvetica", fontSize=8, leading=10)
    head = pdf_style("head", fontName="Helvetica-Bold", fontSize=8, leading=10)
    story: list[Any] = []
    pdf_header(story, stmt.meta)
    header = [
        "S No.",
        "Value Date",
        "Transaction Date",
        "Cheque No.",
        "Transaction Remarks",
        "Withdrawal Amt.",
        "Deposit Amt.",
        "Balance",
    ]
    data = [[Paragraph(cell, head) for cell in header]]
    for index, row in enumerate(stmt.rows, start=1):
        withdrawal = parse_money(row.get("withdrawal"), "withdrawal")
        deposit = parse_money(row.get("deposit"), "deposit")
        balance = parse_money(row.get("balance"), "balance")
        assert balance is not None
        data.append(
            [
                str(index),
                format_date(str(row["value_date"])),
                format_date(str(row["date"])),
                escape(str(row.get("cheque", "-"))),
                Paragraph(escape(str(row["remarks"])), small),
                format_indian(withdrawal) if withdrawal is not None else "",
                format_indian(deposit) if deposit is not None else "",
                format_indian(balance),
            ]
        )
    widths = [9 * mm, 18 * mm, 20 * mm, 15 * mm, 52 * mm, 19 * mm, 19 * mm, 22 * mm]
    table = Table(data, colWidths=widths, repeatRows=1)
    table.setStyle(
        TableStyle(
            [
                ("GRID", (0, 0), (-1, -1), 0.4, colors.HexColor("#9A9A9A")),
                ("BACKGROUND", (0, 0), (-1, 0), colors.HexColor("#E8E8E8")),
                ("VALIGN", (0, 0), (-1, -1), "TOP"),
                ("FONTNAME", (0, 1), (-1, -1), "Helvetica"),
                ("FONTSIZE", (0, 1), (-1, -1), 8),
                ("ALIGN", (5, 1), (-1, -1), "RIGHT"),
                ("LEFTPADDING", (0, 0), (-1, -1), 3),
                ("RIGHTPADDING", (0, 0), (-1, -1), 3),
                ("TOPPADDING", (0, 0), (-1, -1), 3),
                ("BOTTOMPADDING", (0, 0), (-1, -1), 3),
            ]
        )
    )
    story.append(table)
    return build_pdf(story, f"{stmt.meta['institution']} - {stmt.meta['title']}")


def render_generic_csv(stmt: Statement) -> bytes:
    buffer = io.StringIO()
    writer = csv.writer(buffer, lineterminator="\n")
    writer.writerow(["date", "description", "ref", "amount", "balance"])
    for row in stmt.rows:
        amount = parse_money(row.get("amount"), "amount")
        balance = parse_money(row.get("balance"), "balance")
        assert amount is not None and balance is not None
        writer.writerow(
            [
                str(row["date"]),
                str(row["description"]),
                str(row.get("ref", "")),
                f"{amount:.2f}",
                f"{balance:.2f}",
            ]
        )
    return buffer.getvalue().encode("utf-8")


def render(stmt: Statement) -> bytes:
    if stmt.template == "hdfc_savings_pdf":
        return render_hdfc(stmt)
    if stmt.template == "icici_savings_pdf":
        return render_icici(stmt)
    return render_generic_csv(stmt)


def discover_specs(arguments: list[str]) -> list[Path]:
    if arguments:
        return [Path(arg).resolve() for arg in arguments]
    return sorted(SPECS_DIR.rglob("*.json"))


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("specs", nargs="*", help="spec JSON files (default: all under fixtures/specs)")
    parser.add_argument("--check", action="store_true", help="verify outputs match specs without writing")
    args = parser.parse_args(argv)

    specs = discover_specs(args.specs)
    if not specs:
        print(f"no specs found under {SPECS_DIR}", file=sys.stderr)
        return 1
    outputs: set[Path] = set()
    failures = 0
    for spec_path in specs:
        try:
            stmt = load_spec(spec_path)
        except SpecError as exc:
            print(f"ERROR {spec_path}: {exc}", file=sys.stderr)
            failures += 1
            continue
        if stmt.output in outputs:
            print(f"ERROR {spec_path}: duplicate output {stmt.output}", file=sys.stderr)
            failures += 1
            continue
        outputs.add(stmt.output)
        data = render(stmt)
        relative = stmt.output.relative_to(REPO_ROOT).as_posix()
        if args.check:
            if not stmt.output.exists():
                print(f"MISSING {relative}", file=sys.stderr)
                failures += 1
            elif stmt.output.read_bytes() != data:
                print(f"STALE {relative}", file=sys.stderr)
                failures += 1
        else:
            stmt.output.parent.mkdir(parents=True, exist_ok=True)
            stmt.output.write_bytes(data)
            print(f"wrote {relative} ({len(data)} bytes)")
    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main())
