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
            "Choose a photo",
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
            "Choose a JPEG or PNG photo (up to 20 MiB). Everything runs offline on this device.",
            "No photo",
            "Verifying film data…",
            "Reading photo…",
            "Developing photo (up to 1024 px)…",
            "Developing single crystals (central 1 mm, 4 µm/px)…",
            "Saving photo…",
            "Development cancelled. Showing the last completed result.",
            "Saved: ",
            "The file could not be saved",
            "Develop a photo first before saving.",
            "Develop",
            "Full frame simulation, up to 1024 px on the long side.",
            "Inspect crystals",
            "Central 1 mm patch developed crystal by crystal at 4 µm/px.",
            "Centre box marks the 1 mm patch inspected in crystal mode.",
            "Central 1 mm × 1 mm on a 36 mm frame, 4 µm per pixel.",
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
            "Another piece of the same film with a different crystal layout.",
            "New sample",
            "Print on",
            "The paper, print film or scanner that receives the negative.",
            "Paper grade",
            "Contrast of the paper. 2 is normal, 5 is the hardest.",
            "Slide film is looked at directly, so there is nothing to print.",
            new String[]{"All", "Colour", "Cinema", "Slide", "B&W"},
            "measured",
            "estimated",
            "RAW and DNG files are not supported on mobile. Please choose a JPEG or PNG photo.",
            "Only JPEG and PNG photos are supported.",
            "This photo exceeds the 20 MiB limit.",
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
            "JPEG 또는 PNG 사진(최대 20 MiB)을 선택하세요. 모든 과정이 기기 안에서 오프라인으로 실행됩니다.",
            "사진 없음",
            "필름 데이터 확인 중…",
            "사진 읽는 중…",
            "사진 현상 중 (최대 1024 px)…",
            "결정 하나하나 현상 중 (중앙 1 mm, 4 µm/px)…",
            "사진 저장 중…",
            "현상을 취소했습니다. 마지막 완성 결과를 유지합니다.",
            "저장했습니다: ",
            "파일을 저장할 수 없습니다",
            "저장하기 전에 먼저 사진을 현상하세요.",
            "현상",
            "전체 프레임 시뮬레이션, 긴 변 최대 1024 px.",
            "결정 확대",
            "중앙 1 mm 영역을 4 µm/px로 결정 하나하나 현상합니다.",
            "중앙의 사각형은 결정 확대 모드에서 확인하는 1 mm 영역입니다.",
            "36 mm 프레임의 중앙 1 mm × 1 mm 영역, 픽셀당 4 µm.",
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
            "같은 필름의 다른 조각으로, 결정 배치가 달라집니다.",
            "다른 조각",
            "출력",
            "네거티브를 옮길 인화지, 프린트 필름 또는 스캐너입니다.",
            "인화지 호수",
            "인화지의 대비입니다. 2호가 보통, 5호가 가장 강합니다.",
            "슬라이드 필름은 그대로 보는 필름이라 인화 단계가 없습니다.",
            new String[]{"전체", "컬러", "시네마", "슬라이드", "흑백"},
            "측정값",
            "추정",
            "모바일에서는 RAW 및 DNG 파일을 지원하지 않습니다. JPEG 또는 PNG 사진을 선택하세요.",
            "JPEG 및 PNG 사진만 지원합니다.",
            "이 사진은 20 MiB 제한을 초과합니다.",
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
            if (r.sourceWidth > 0 && r.sourceHeight > 0
                    && (r.sourceWidth != r.width || r.sourceHeight != r.height)) {
                sb.append(ko ? " (원본 " : " (from ")
                        .append(r.sourceWidth).append("×").append(r.sourceHeight).append(")");
            }
        }
        if (r.effectivePrint != null && catalog != null) {
            WireModels.PrintInfo p = catalog.findPrint(r.effectivePrint);
            if (p != null) {
                sb.append(" · ").append(p.fullDisplayName());
            }
        }
        sb.append(String.format(Locale.US, " · %.0f ms", Double.valueOf(r.elapsedMs)));
        return sb.toString();
    }
}
