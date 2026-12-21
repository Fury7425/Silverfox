package org.silverfox.mobile;

import java.util.Locale;

/**
 * English and Korean copy following PRODUCT.md and desktop Silverfox (app/src/words.rs):
 * real photographic terms followed by plain-word explanations.
 */
public final class Strings {
    public final boolean ko;

    // Header & top actions
    public final String appName;
    public final String openPhoto;
    public final String savePhoto;
    public final String aboutSources;
    public final String otherLang;
    public final String darkBody;
    public final String silverBody;
    public final String resetRealFilm;
    public final String cancel;
    public final String retry;
    public final String close;

    // Empty state & status
    public final String emptyTitle;
    public final String emptyBody;
    public final String noPhoto;
    public final String loadingProfiles;
    public final String loadingPhoto;
    public final String developingStatistical;
    public final String developingCrystals;
    public final String savingPhoto;
    public final String renderCancelled;
    public final String savedPrefix;
    public final String saveFailed;
    public final String noResultToSave;

    // Modes
    public final String modeDevelop;
    public final String modeDevelopHelp;
    public final String modeCrystals;
    public final String modeCrystalsHelp;
    public final String centerPatchCaption;
    public final String crystalPatchCaption;

    // Physical section headings
    public final String sectionCamera;
    public final String sectionFilm;
    public final String sectionPrint;

    // Controls: real term + plain explanation
    public final String exposureLabel;
    public final String exposureHelp;
    public final String filmStockLabel;
    public final String filmStockHelp;
    public final String developmentLabel;
    public final String developmentHelp;
    public final String grainLabel;
    public final String grainHelp;
    public final String grainDisabledCrystal;
    public final String seedLabel;
    public final String seedHelp;
    public final String nextSeed;
    public final String printLabel;
    public final String printHelp;
    public final String gradeLabel;
    public final String gradeHelp;
    public final String slideNoPrint;

    // Film groups & badges
    public final String[] groups;
    public final String measured;
    public final String estimated;

    // Validation & errors
    public final String errRawNotSupported;
    public final String errFormatNotSupported;
    public final String errFileTooLarge;
    public final String errReadFailed;
    public final String errPickerUnavailable;
    public final String errNoProfiles;
    public final String errDecodeOutput;

    // About / Sources dialog
    public final String aboutTitle;
    public final String aboutOfflineNote;
    public final String aboutFilmSources;
    public final String aboutPrintSources;
    public final String aboutLicensesTitle;
    public final String aboutChangelogTitle;
    public final String aboutSpektrafilmTitle;
    public final String previewAltStatistical;
    public final String previewAltCrystal;

    private Strings(
            boolean ko,
            String appName,
            String openPhoto,
            String savePhoto,
            String aboutSources,
            String otherLang,
            String darkBody,
            String silverBody,
            String resetRealFilm,
            String cancel,
            String retry,
            String close,
            String emptyTitle,
            String emptyBody,
            String noPhoto,
            String loadingProfiles,
            String loadingPhoto,
            String developingStatistical,
            String developingCrystals,
            String savingPhoto,
            String renderCancelled,
            String savedPrefix,
            String saveFailed,
            String noResultToSave,
            String modeDevelop,
            String modeDevelopHelp,
            String modeCrystals,
            String modeCrystalsHelp,
            String centerPatchCaption,
            String crystalPatchCaption,
            String sectionCamera,
            String sectionFilm,
            String sectionPrint,
            String exposureLabel,
            String exposureHelp,
            String filmStockLabel,
            String filmStockHelp,
            String developmentLabel,
            String developmentHelp,
            String grainLabel,
            String grainHelp,
            String grainDisabledCrystal,
            String seedLabel,
            String seedHelp,
            String nextSeed,
            String printLabel,
            String printHelp,
            String gradeLabel,
            String gradeHelp,
            String slideNoPrint,
            String[] groups,
            String measured,
            String estimated,
            String errRawNotSupported,
            String errFormatNotSupported,
            String errFileTooLarge,
            String errReadFailed,
            String errPickerUnavailable,
            String errNoProfiles,
            String errDecodeOutput,
            String aboutTitle,
            String aboutOfflineNote,
            String aboutFilmSources,
            String aboutPrintSources,
            String aboutLicensesTitle,
            String aboutChangelogTitle,
            String aboutSpektrafilmTitle,
            String previewAltStatistical,
            String previewAltCrystal
    ) {
        this.ko = ko;
        this.appName = appName;
        this.openPhoto = openPhoto;
        this.savePhoto = savePhoto;
        this.aboutSources = aboutSources;
        this.otherLang = otherLang;
        this.darkBody = darkBody;
        this.silverBody = silverBody;
        this.resetRealFilm = resetRealFilm;
        this.cancel = cancel;
        this.retry = retry;
        this.close = close;
        this.emptyTitle = emptyTitle;
        this.emptyBody = emptyBody;
        this.noPhoto = noPhoto;
        this.loadingProfiles = loadingProfiles;
        this.loadingPhoto = loadingPhoto;
        this.developingStatistical = developingStatistical;
        this.developingCrystals = developingCrystals;
        this.savingPhoto = savingPhoto;
        this.renderCancelled = renderCancelled;
        this.savedPrefix = savedPrefix;
        this.saveFailed = saveFailed;
        this.noResultToSave = noResultToSave;
        this.modeDevelop = modeDevelop;
        this.modeDevelopHelp = modeDevelopHelp;
        this.modeCrystals = modeCrystals;
        this.modeCrystalsHelp = modeCrystalsHelp;
        this.centerPatchCaption = centerPatchCaption;
        this.crystalPatchCaption = crystalPatchCaption;
        this.sectionCamera = sectionCamera;
        this.sectionFilm = sectionFilm;
        this.sectionPrint = sectionPrint;
        this.exposureLabel = exposureLabel;
        this.exposureHelp = exposureHelp;
        this.filmStockLabel = filmStockLabel;
        this.filmStockHelp = filmStockHelp;
        this.developmentLabel = developmentLabel;
        this.developmentHelp = developmentHelp;
        this.grainLabel = grainLabel;
        this.grainHelp = grainHelp;
        this.grainDisabledCrystal = grainDisabledCrystal;
        this.seedLabel = seedLabel;
        this.seedHelp = seedHelp;
        this.nextSeed = nextSeed;
        this.printLabel = printLabel;
        this.printHelp = printHelp;
        this.gradeLabel = gradeLabel;
        this.gradeHelp = gradeHelp;
        this.slideNoPrint = slideNoPrint;
        this.groups = groups;
        this.measured = measured;
        this.estimated = estimated;
        this.errRawNotSupported = errRawNotSupported;
        this.errFormatNotSupported = errFormatNotSupported;
        this.errFileTooLarge = errFileTooLarge;
        this.errReadFailed = errReadFailed;
        this.errPickerUnavailable = errPickerUnavailable;
        this.errNoProfiles = errNoProfiles;
        this.errDecodeOutput = errDecodeOutput;
        this.aboutTitle = aboutTitle;
        this.aboutOfflineNote = aboutOfflineNote;
        this.aboutFilmSources = aboutFilmSources;
        this.aboutPrintSources = aboutPrintSources;
        this.aboutLicensesTitle = aboutLicensesTitle;
        this.aboutChangelogTitle = aboutChangelogTitle;
        this.aboutSpektrafilmTitle = aboutSpektrafilmTitle;
        this.previewAltStatistical = previewAltStatistical;
        this.previewAltCrystal = previewAltCrystal;
    }

    public static final Strings EN = new Strings(
            false,
            "Silverfox",
            "Choose photo",
            "Save",
            "Sources & About",
            "한국어",
            "Dark body",
            "Silver body",
            "Back to the real film",
            "Cancel",
            "Retry",
            "Close",
            "Your photo, on film",
            "JPEG or opaque PNG up to 64 MiB / 64 MP. Uncompressed Bayer DNG or compressed Sony A7 III ARW up to 96 MiB / 32 MP. Some variants are unsupported.",
            "No photo",
            "Verifying film data…",
            "Reading photo…",
            "Developing photo…",
            "Developing single crystals (central 1 mm, 4 µm/px)…",
            "Preparing to save…",
            "Cancelled.",
            "Saved: ",
            "The file could not be saved",
            "Develop a photo or render a crystal patch first.",
            "Develop",
            "Full frame simulation, up to 1024 px on the long side.",
            "Inspect Crystals",
            "Central 1 mm patch developed crystal by crystal at 4 µm/px.",
            "Centre box marks the 1 mm patch inspected in crystal mode.",
            "Central 1 × 1 mm patch · 4 µm/px.",
            "Camera",
            "Film",
            "Print",
            "Exposure",
            "Light reaching the film. One stop is double.",
            "Film stock",
            "Physical emulsion profile: spectral sensitivity, curves, dyes, and grain.",
            "Development",
            "The maker's own curves. Pushing adds contrast and grain.",
            "Grain",
            "The crystals that form the picture. 1.0 is the real film.",
            "Grain strength is disabled in Inspect crystals mode — every crystal is developed physically.",
            "Grain sample",
            "Changes the seed for your next render.",
            "New sample",
            "Print on",
            "The paper, print film or scanner that receives the negative.",
            "Paper grade",
            "Contrast of the paper. 2 is normal, 5 is the hardest.",
            "Slide film is looked at directly, so there is nothing to print.",
            new String[]{"All", "Colour", "Cinema", "Slide", "B&W"},
            "measured",
            "estimated",
            "Unsupported RAW or TIFF. Try uncompressed Bayer DNG or compressed Sony A7 III ARW.",
            "Choose JPEG, opaque PNG, supported DNG or Sony ARW.",
            "File too large. JPEG and PNG allow 64 MiB each, RAW allows 96 MiB.",
            "This file could not be opened.",
            "No system file picker is available on this device.",
            "Film profiles could not be verified or loaded.",
            "The rendered image could not be decoded.",
            "Sources & Licenses",
            "Silverfox runs completely offline with no network, camera, or broad storage permissions. Photos are opened and saved only through Android's system document picker.",
            "Current film profile sources",
            "Current print profile sources",
            "Data & libraries (LICENSES.md)",
            "Profile modifications (CHANGELOG.txt)",
            "spektrafilm CC BY-SA 4.0 license",
            "The photo developed on the chosen film, with a marker at the central 1 mm area.",
            "Central 1 mm crystal-by-crystal development of the photo at 4 micrometres per pixel."
    );

    public static final Strings KO = new Strings(
            true,
            "Silverfox",
            "사진 선택",
            "저장",
            "출처 및 정보",
            "English",
            "검정 바디",
            "실버 바디",
            "실제 필름 값으로",
            "취소",
            "다시 시도",
            "닫기",
            "내 사진을 필름으로",
            "JPEG 및 불투명 PNG는 64 MiB / 64 MP까지, 비압축 베이어 DNG 및 압축 Sony A7 III ARW는 96 MiB / 32 MP까지 지원합니다. 일부 형식은 제외됩니다.",
            "사진 없음",
            "필름 데이터 확인 중…",
            "사진 읽는 중…",
            "사진 현상 중…",
            "결정 하나하나 현상 중 (중앙 1 mm, 4 µm/px)…",
            "저장 준비 중…",
            "취소했습니다.",
            "저장했습니다: ",
            "파일을 저장할 수 없습니다",
            "사진을 현상하거나 결정 패치를 먼저 만드세요.",
            "현상",
            "전체 프레임 시뮬레이션, 긴 변 최대 1024 px.",
            "결정 확대",
            "중앙 1 mm 영역을 4 µm/px로 결정 하나하나 현상합니다.",
            "중앙의 사각형은 결정 확대 모드에서 확인하는 1 mm 영역입니다.",
            "중앙 1 × 1 mm 패치 · 픽셀당 4 µm.",
            "카메라",
            "필름",
            "인화",
            "노출",
            "필름이 받는 빛입니다. 1스톱은 두 배입니다.",
            "필름",
            "실제 유제 프로필: 분광 감도, 특성 곡선, 염료, 입자.",
            "현상",
            "제조사가 측정한 곡선입니다. 푸시하면 대비와 입자가 늘어납니다.",
            "입자",
            "상을 만드는 은염 결정입니다. 1.0이 실제 필름입니다.",
            "결정 확대 모드에서는 입자 강도가 비활성화됩니다. 모든 은염 결정을 물리적으로 현상합니다.",
            "입자 샘플",
            "다음 현상에 사용할 시드를 바꿉니다.",
            "다른 조각",
            "출력",
            "네거티브를 옮길 인화지, 프린트 필름 또는 스캐너입니다.",
            "인화지 호수",
            "인화지의 대비입니다. 2호가 보통, 5호가 가장 강합니다.",
            "슬라이드 필름은 그대로 보는 필름이라 인화 단계가 없습니다.",
            new String[]{"전체", "컬러", "시네마", "슬라이드", "흑백"},
            "측정값",
            "추정",
            "지원하지 않는 RAW 또는 TIFF입니다. 비압축 베이어 DNG 또는 압축 Sony A7 III ARW를 선택하세요.",
            "JPEG, 불투명 PNG, 지원되는 DNG 또는 Sony ARW를 선택하세요.",
            "용량 초과입니다. JPEG와 PNG는 64 MiB, RAW는 96 MiB까지 지원합니다.",
            "이 파일을 열 수 없습니다.",
            "이 기기에서 시스템 파일 선택기를 열 수 없습니다.",
            "필름 프로필을 검증하거나 불러올 수 없습니다.",
            "현상된 이미지를 읽을 수 없습니다.",
            "출처 및 라이선스",
            "Silverfox는 네트워크, 카메라, 전체 저장소 권한 없이 완전히 오프라인으로 동작합니다. 사진은 Android 시스템 문서 선택기를 통해서만 열고 저장합니다.",
            "현재 필름 프로필 출처",
            "현재 인화 프로필 출처",
            "데이터 및 라이브러리 (LICENSES.md)",
            "프로필 변경 내역 (CHANGELOG.txt)",
            "spektrafilm CC BY-SA 4.0 라이선스",
            "선택한 필름으로 현상된 사진이며 중앙 1 mm 영역이 표시되어 있습니다.",
            "픽셀당 4 마이크로미터로 중앙 1 mm 영역을 결정 단위로 현상한 결과입니다."
    );

    public static Strings forLang(boolean korean) {
        return korean ? KO : EN;
    }

    public static boolean isSystemKorean() {
        Locale loc = Locale.getDefault();
        return loc != null && "ko".equalsIgnoreCase(loc.getLanguage());
    }

    public String shortDevelopment(String devName) {
        if (devName == null) {
            return "";
        }
        String s = devName.replace("Push to EI ", "EI ").replace("Pull to EI ", "EI ");
        if (ko) {
            return s.replace("Normal", "표준").replace("Push", "푸시").replace("Pull", "풀");
        }
        return s;
    }

    public String shortGrade(String gradeName) {
        if (gradeName == null) {
            return "";
        }
        String stripped = gradeName.replace("Grade ", "").trim();
        return ko ? (stripped + "호") : stripped;
    }

    public static String formatSignedEv(double ev) {
        double rounded = Math.round(ev * 10.0) / 10.0;
        if (Math.abs(rounded) < 0.05) {
            return "0.0 EV";
        }
        String sign = rounded < 0 ? "−" : "+";
        return String.format(Locale.US, "%s%.1f EV", sign, Double.valueOf(Math.abs(rounded)));
    }

    public static String formatGrain(double grain) {
        return String.format(Locale.US, "%.1f", Double.valueOf(grain));
    }

    public String formatCrystalCount(double v) {
        if (ko) {
            if (v >= 1e8) {
                return formatCompact(v / 1e8) + "억개 결정";
            }
            if (v >= 1e6) {
                return String.format(Locale.US, "%.0f만개 결정", Double.valueOf(v / 1e4));
            }
            return String.format(Locale.US, "%,.0f개 결정", Double.valueOf(v));
        }
        if (v >= 1e9) {
            return formatCompact(v / 1e9) + " billion crystals";
        }
        if (v >= 1e6) {
            return formatCompact(v / 1e6) + " million crystals";
        }
        return String.format(Locale.US, "%,.0f crystals", Double.valueOf(v));
    }

    private static String formatCompact(double v) {
        return v < 10.0
                ? String.format(Locale.US, "%.1f", Double.valueOf(v))
                : String.format(Locale.US, "%.0f", Double.valueOf(v));
    }

    public String formatRenderSummary(WireModels.RenderResult r, WireModels.Catalog catalog) {
        return formatRenderSummary(r, catalog, true);
    }

    String formatRenderSummary(WireModels.RenderResult r, WireModels.Catalog catalog, boolean showSource) {
        StringBuilder sb = new StringBuilder();
        if (WireModels.MODE_CRYSTAL.equals(r.mode)) {
            if (r.areaMm != null && r.areaMm.length == 4) {
                sb.append(String.format(Locale.US, "%.1f × %.1f mm", Double.valueOf(r.areaMm[2]), Double.valueOf(r.areaMm[3])));
            } else {
                sb.append("1.0 × 1.0 mm");
            }
            sb.append(" · ").append(r.width).append("×").append(r.height).append(" px");
            if (r.crystalCount != null) {
                sb.append(" · ").append(formatCrystalCount(r.crystalCount.doubleValue()));
            }
        } else {
            sb.append(r.width).append("×").append(r.height).append(" px");
            if (showSource && r.sourceWidth > 0 && r.sourceHeight > 0
                    && (r.sourceWidth != r.width || r.sourceHeight != r.height)) {
                sb.append(ko ? " (입력 " : " (from ")
                        .append(r.sourceWidth).append("×").append(r.sourceHeight).append(")");
            }
        }
        if (r.creative != null) sb.append(" · ").append(creativeSummary(r.creative));
        if (r.effectivePrint != null && catalog != null) {
            WireModels.PrintInfo p = catalog.findPrint(r.effectivePrint);
            if (p != null) {
                sb.append(" · ").append(p.fullDisplayName());
            }
        }
        sb.append(String.format(Locale.US, " · %.0f ms", Double.valueOf(r.elapsedMs)));
        return sb.toString();
    }

    String review() { return ko ? "결과 보기" : "Review results"; }
    String saved(String name) {
        return name == null ? (ko ? "저장했습니다" : "Saved") : savedPrefix + name;
    }
    String workflow(boolean patch, boolean batch, String saveLabel) {
        String picker = ko ? "Android 파일 선택기에서 폴더를 선택하고 저장을 누르세요."
                : "choose a folder and tap Save in Android’s picker.";
        String steps = process(patch, batch) + " → " + saveLabel + " → " + picker;
        if (batch) {
            String contents = patch
                    ? (ko ? "패치 ZIP에는 생성에 성공한 패치 JPEG만 포함됩니다. 보관은 파일을 저장하지 않습니다."
                          : "The patch ZIP includes only successfully rendered patch JPEGs. Keep Patches doesn’t save a file.")
                    : (ko ? "사진 ZIP에는 현상에 성공한 사진 JPEG만 포함됩니다. 패치는 별도 ZIP으로 저장하세요."
                          : "The photo ZIP includes only successfully developed photo JPEGs. Save patches in a separate ZIP.");
            return steps + "\n" + contents;
        }
        if (patch) return (ko ? "선택 사항 · " : "Optional · ") + steps + (ko
                ? "\n패치 보관은 이 세션에서만 유지되며 파일로 저장되지 않습니다."
                : "\nKeep Patch marks it for this session. It doesn’t save a file.");
        return openPhoto + " → " + steps + (ko
                ? "\n사진 현상 결과는 미리보기이며 자동 저장되지 않습니다. 결정 패치는 선택 사항입니다."
                : "\nDevelop shows a preview. It doesn’t save a file. Crystal patches are optional.");
    }
    String sizeChoice() { return ko ? "저장할 크기 선택" : "Choose export size"; }
    String maximum() { return ko ? "최대 크기 (원본)" : "Maximum (original)"; }
    String smallerBatch() { return ko ? "축소본 (½ 이하, 최대 4096 px)"
            : "Smaller copies (≤ ½, up to 4096 px)"; }
    String cacheLost() {
        return ko ? "캐시된 결과가 없거나 손상되었습니다. 나머지 재시도를 눌러 다시 만드세요."
                : "A cached result is missing or damaged. Tap Retry remaining to render it again.";
    }
    String sampleInfo() { return ko ? "다른 조각이란?" : "What does New sample change?"; }
    String sampleExplanation() {
        return ko ? "다른 조각은 시드만 바꿉니다. 필름, 설정과 입자 강도는 그대로입니다. 다음 현상 시 입자 무늬가 달라집니다. 강도가 0이거나 입자 데이터가 없으면 차이가 없습니다. 결정 패치에서는 강도와 무관하게 각 셀의 결정 수가 달라집니다."
                : "New sample changes only the seed. Film, settings and grain strength stay the same. Tap Develop to see a new grain pattern. At zero strength or without grain data, the photo stays the same. The next crystal patch samples new crystal counts per cell, independent of strength.";
    }
    String saveAction(boolean patch, boolean batch, boolean reduced) {
        if (batch) return patch ? (ko ? "패치 ZIP 저장" : "Save Patches ZIP") : (ko ? "사진 ZIP 저장" : "Save Photos ZIP");
        if (patch) return ko ? "패치 저장" : "Save Patch";
        return reduced ? smallerPhoto() : ko ? "원본 해상도로 저장" : "Save Full Resolution";
    }
    String exportSize(String dimensions) {
        return (ko ? "최대 저장 크기 " : "Maximum export ") + dimensions + " px";
    }
    String previewSize(String dimensions, WireModels.RenderResult export) {
        String size = exportSize(dimensions);
        if (export != null) size += (ko ? " · 준비됨 " : " · Prepared ") + export.width + "×" + export.height;
        return size + (ko ? " · 미리보기 " : " · Preview ");
    }
    String photoFormats() { return "JPEG · PNG · DNG · Sony ARW"; }
    String allFiles() { return ko ? "모든 파일 (RAW가 보이지 않을 때)" : "All files (if RAW is missing)"; }
    String sensorPreview(String format) { return format + (ko ? " 센서 미리보기" : " sensor preview"); }
    String halation() { return ko ? "할레이션" : "Halation"; }
    String resetHalation() { return ko ? "1배로 재설정" : "Reset to 1×"; }
    String halationHelp(boolean patch) {
        if (patch) return ko ? "결정 패치는 항상 필름 기본값을 사용합니다." : "Crystal patches always use the stock setting.";
        return ko ? "0배는 끄기, 1배는 필름 기본값입니다. 최대 5배까지 조절할 수 있으며 밝은 부분의 번짐은 필름과 장면에 따라 다릅니다."
                : "0× off · 1× stock · up to 5×. Glow around bright areas varies with the film and scene.";
    }
    String creative() { return ko ? "크리에이티브 할레이션" : "Creative Halation"; }
    String creativeSummary(WireModels.CreativeHalation effect) {
        return creative() + " " + strengthValue(effect.strength) + " · " + spreadValue(effect.spread);
    }
    String creativeHelp() {
        return ko ? "현상 전용 예술 효과로, 실제 필름 특성과 다릅니다. 위 설정에 빛 번짐을 더합니다. 강도는 밝기, 확산은 필름 위 번짐 폭입니다. 값을 누르면 초기화됩니다."
                : "Develop only. This artistic glow goes beyond the film profile. Strength adds light to the setting above. Spread sets its reach on film. Tap a value to reset.";
    }
    String strength() { return ko ? "강도" : "Strength"; }
    String spread() { return ko ? "확산" : "Spread"; }
    String strengthValue(double percent) {
        return String.format(Locale.US, "%.0f%%", percent) + (percent == 100 ? (ko ? " · 강하게" : " · Strong") : "");
    }
    String spreadValue(double mm) { return String.format(Locale.US, "%.2f mm", mm); }
    String resetCreative(String value) { return ko ? value + "로 초기화" : "Reset to " + value; }
    String comparisonAction(boolean open) {
        if (open) return ko ? "할레이션 미리보기 닫기" : "Close halation preview";
        return ko ? "할레이션 미리보기" : "Halation preview";
    }
    String comparisonLabel(String value, boolean loading, boolean failed) {
        if (loading) return ko ? "할레이션 비교 준비 중…" : "Preparing halation preview…";
        if (failed) return ko ? "비교할 수 없습니다. 닫은 뒤 다시 시도하세요." : "Comparison unavailable. Close and retry.";
        return value + (ko ? " 미리보기 · 길게 누르면 기본값(1배)으로 표시됩니다." : " preview · Hold for 1× stock. Pinch to zoom.");
    }
    String previousDevelop() { return ko ? "이전 현상 결과입니다. 변경 사항을 저장하려면 다시 현상하세요."
            : "Previous Develop. Develop again to save your changes."; }
    String original() { return ko ? "원본 미리보기" : "Original preview"; }
    String holdBefore() { return ko ? "길게 눌러 비교하고 두 손가락으로 확대하세요." : "Hold to compare. Pinch to zoom."; }
    String applied() { return ko ? " 보관됨" : " Kept."; }
    String keepPatch(boolean batch) {
        return ko ? "패치 보관" : batch ? "Keep Patches" : "Keep Patch";
    }
    String process(boolean crystal, boolean batch) {
        if (crystal) return batch ? (ko ? "결정 패치 일괄 생성" : "Render Crystal Patches")
                : (ko ? "결정 패치 생성" : "Render Crystal Patch");
        return batch ? (ko ? "일괄 현상" : "Develop batch") : (ko ? "사진 현상" : "Develop photo");
    }
    String renderingPhoto() { return ko ? "원본에서 사진 현상 중…" : "Developing from the original…"; }
    String smallerPhoto() { return ko ? "축소 사진 저장" : "Save Smaller Photo"; }
    String retryRemaining() { return ko ? "나머지 재시도" : "Retry remaining"; }
    String editBatch() { return ko ? "설정 변경" : "Edit batch"; }
    String discard() { return ko ? "삭제" : "Discard results"; }
    String discardQuestion() {
        return ko ? "캐시된 사진과 패치 결과를 모두 삭제할까요? 보관하려면 사진 ZIP과 패치 ZIP을 각각 먼저 저장하세요. 각 ZIP에는 처리에 성공한 JPEG만 포함됩니다. 원본과 이미 저장한 파일은 유지됩니다."
                : "Discard both cached sets of photos and patches? Save the photo ZIP and patch ZIP separately first. Each includes only successful JPEGs. Originals and saved files stay unchanged.";
    }
    String selection(int count) { return ko ? count + "장 선택됨" : count + " photos selected"; }
    String selectionLimit() {
        return ko ? "한 번에 최대 64장까지 선택하세요." : "Select up to 64 photos at a time.";
    }
    String crystalProgress(double fraction, long seconds) {
        if (fraction < 0) return developingCrystals;
        if (fraction >= 1) return ko ? "마무리 중…" : "Finishing patch…";
        String label = (ko ? "결정 현상 " : "Crystal layers ") + (int) (fraction * 100) + "%";
        if (seconds < 0) return label;
        return label + (ko ? " · 약 " + seconds + "초 남음" : " · about " + seconds + " s left");
    }
    String batchSummary(java.util.List<PhotoWorkflow.Item> items, int successes) {
        StringBuilder text = new StringBuilder();
        text.append(successes).append(" / ").append(items.size()).append(ko ? " 완료" : " ready");
        for (int i = 0; i < items.size(); i++) {
            PhotoWorkflow.Item item = items.get(i);
            text.append('\n').append(i + 1).append(". ");
            if (item.name != null && !item.name.isEmpty()) text.append(item.name).append(" · ");
            switch (item.status) {
                case WORKING:
                    text.append(ko ? "처리 중" : "Processing…");
                    if (!item.detail.isEmpty()) text.append(" · ").append(item.detail);
                    break;
                case FAILED: text.append(ko ? "실패 · " : "Failed · ").append(item.detail); break;
                case CANCELLED: text.append(ko ? "취소됨" : "Cancelled"); break;
                case READY: text.append(ko ? "완료" : "Ready"); break;
                case REDUCED: text.append(ko ? "축소 후 완료" : "Ready · reduced"); break;
                default: text.append(ko ? "대기 중" : "Waiting");
            }
            if (item.result != null) text.append(" · ").append(item.result.width).append("×").append(item.result.height);
        }
        return text.toString();
    }
}
