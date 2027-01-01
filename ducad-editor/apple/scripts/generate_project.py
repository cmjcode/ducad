#!/usr/bin/env python3
"""
DUCAD Xcode Project & Schemes Generator
Generates a complete, standard DUCAD.xcodeproj for iOS (iPadOS) and macOS App Store Connect publishing.
"""

import os
import re
import sys
import tempfile

def generate(editor_dir, xcode_dir):
    """Tulis project.pbxproj dan kedua skema ke `xcode_dir`."""
    schemes_dir = os.path.join(xcode_dir, "xcshareddata", "xcschemes")
    os.makedirs(schemes_dir, exist_ok=True)

    # Determine Version from VERSION file or Cargo.toml
    version = "0.1.0"
    root_dir = os.path.dirname(editor_dir)
    for v_file in [os.path.join(root_dir, "VERSION"), os.path.join(editor_dir, "VERSION")]:
        if os.path.exists(v_file):
            try:
                with open(v_file, "r", encoding="utf-8") as vf:
                    val = vf.read().strip()
                    if val:
                        version = val
                        break
            except Exception:
                pass
    if version == "0.1.0":
        cargo_path = os.path.join(editor_dir, "Cargo.toml")
        if os.path.exists(cargo_path):
            try:
                with open(cargo_path, "r", encoding="utf-8") as cf:
                    m = re.search(r'\[workspace\.package\][\s\S]*?version\s*=\s*"([^"]+)"', cf.read())
                    if m:
                        version = m.group(1)
            except Exception:
                pass

    # MAYOR*1000000 + MINOR*1000 + PATCH: monoton terhadap semver, sama dengan
    # scripts/release-tag.sh dan build_macos.sh. iPad memakai pencacah sendiri
    # (apple/ios/BUILD_NUMBER) yang diberikan build_ipad.sh ke xcodebuild.
    major, minor, patch = (int(x) for x in version.split("-")[0].split("."))
    build_number = str(major * 1_000_000 + minor * 1_000 + patch)

    # UUIDs
    # Project & Roots
    proj_uuid = "100000000000000000000001"
    main_group_uuid = "100000000000000000000002"
    products_group_uuid = "100000000000000000000003"
    apple_group_uuid = "100000000000000000000004"
    ios_group_uuid = "100000000000000000000005"
    macos_group_uuid = "100000000000000000000006"
    scripts_group_uuid = "100000000000000000000007"
    lproj_group_uuid = "100000000000000000000008"

    # File References
    ref_ios_app = "200000000000000000000001"
    ref_macos_app = "200000000000000000000002"
    ref_xcassets = "200000000000000000000003"
    ref_ios_plist = "200000000000000000000004"
    ref_ios_entitlements = "200000000000000000000005"
    ref_launch_storyboard = "200000000000000000000006"
    ref_macos_plist = "200000000000000000000007"
    ref_macos_entitlements = "200000000000000000000008"
    ref_build_cargo_sh = "200000000000000000000009"
    ref_generate_assets_sh = "20000000000000000000000A"
    ref_publish_xcode_sh = "20000000000000000000000B"
    ref_ios_privacy = "20000000000000000000000C"

    # Build Files (for Resources / Frameworks)
    bf_ios_xcassets = "300000000000000000000001"
    bf_macos_xcassets = "300000000000000000000002"
    bf_ios_launch = "300000000000000000000003"
    bf_ios_privacy = "300000000000000000000004"

    # Native Targets
    target_ios_uuid = "400000000000000000000001"
    target_macos_uuid = "400000000000000000000002"

    # Build Phases - iOS
    bp_ios_cargo = "500000000000000000000001"
    bp_ios_res = "500000000000000000000002"
    bp_ios_fw = "500000000000000000000003"

    # Build Phases - macOS
    bp_macos_cargo = "500000000000000000000004"
    bp_macos_res = "500000000000000000000005"
    bp_macos_fw = "500000000000000000000006"

    # Configuration Lists & Configurations
    cfglist_proj = "600000000000000000000001"
    cfglist_ios = "600000000000000000000002"
    cfglist_macos = "600000000000000000000003"

    cfg_proj_debug = "700000000000000000000001"
    cfg_proj_release = "700000000000000000000002"
    cfg_ios_debug = "700000000000000000000003"
    cfg_ios_release = "700000000000000000000004"
    cfg_macos_debug = "700000000000000000000005"
    cfg_macos_release = "700000000000000000000006"

    pbxproj_content = f"""// !$*UTF8*$!
{{
	archiveVersion = 1;
	classes = {{
	}};
	objectVersion = 56;
	objects = {{

/* Begin PBXBuildFile section */
		{bf_ios_xcassets} /* Assets.xcassets in Resources */ = {{isa = PBXBuildFile; fileRef = {ref_xcassets} /* Assets.xcassets */; }};
		{bf_macos_xcassets} /* Assets.xcassets in Resources */ = {{isa = PBXBuildFile; fileRef = {ref_xcassets} /* Assets.xcassets */; }};
		{bf_ios_launch} /* LaunchScreen.storyboard in Resources */ = {{isa = PBXBuildFile; fileRef = {ref_launch_storyboard} /* LaunchScreen.storyboard */; }};
		{bf_ios_privacy} /* PrivacyInfo.xcprivacy in Resources */ = {{isa = PBXBuildFile; fileRef = {ref_ios_privacy} /* PrivacyInfo.xcprivacy */; }};
/* End PBXBuildFile section */

/* Begin PBXFileReference section */
		{ref_ios_app} /* DUCAD.app */ = {{isa = PBXFileReference; explicitFileType = wrapper.application; includeInIndex = 0; path = DUCAD.app; sourceTree = BUILT_PRODUCTS_DIR; }};
		{ref_macos_app} /* DUCAD.app */ = {{isa = PBXFileReference; explicitFileType = wrapper.application; includeInIndex = 0; path = DUCAD.app; sourceTree = BUILT_PRODUCTS_DIR; }};
		{ref_xcassets} /* Assets.xcassets */ = {{isa = PBXFileReference; lastKnownFileType = folder.assetcatalog; path = Assets.xcassets; sourceTree = "<group>"; }};
		{ref_ios_plist} /* Info.plist */ = {{isa = PBXFileReference; lastKnownFileType = text.plist.xml; path = Info.plist; sourceTree = "<group>"; }};
		{ref_ios_entitlements} /* DUCAD-iOS.entitlements */ = {{isa = PBXFileReference; lastKnownFileType = text.plist.entitlements; path = "DUCAD-iOS.entitlements"; sourceTree = "<group>"; }};
		{ref_launch_storyboard} /* LaunchScreen.storyboard */ = {{isa = PBXFileReference; fileEncoding = 4; lastKnownFileType = file.storyboard; path = LaunchScreen.storyboard; sourceTree = "<group>"; }};
		{ref_ios_privacy} /* PrivacyInfo.xcprivacy */ = {{isa = PBXFileReference; lastKnownFileType = text.xml; path = PrivacyInfo.xcprivacy; sourceTree = "<group>"; }};
		{ref_macos_plist} /* Info.plist */ = {{isa = PBXFileReference; lastKnownFileType = text.plist.xml; path = Info.plist; sourceTree = "<group>"; }};
		{ref_macos_entitlements} /* DUCAD.entitlements */ = {{isa = PBXFileReference; lastKnownFileType = text.plist.entitlements; path = DUCAD.entitlements; sourceTree = "<group>"; }};
		{ref_build_cargo_sh} /* build_cargo.sh */ = {{isa = PBXFileReference; fileEncoding = 4; lastKnownFileType = text.script.sh; path = build_cargo.sh; sourceTree = "<group>"; }};
		{ref_generate_assets_sh} /* generate_assets.sh */ = {{isa = PBXFileReference; fileEncoding = 4; lastKnownFileType = text.script.sh; path = generate_assets.sh; sourceTree = "<group>"; }};
		{ref_publish_xcode_sh} /* publish_xcode.sh */ = {{isa = PBXFileReference; fileEncoding = 4; lastKnownFileType = text.script.sh; path = publish_xcode.sh; sourceTree = "<group>"; }};
/* End PBXFileReference section */

/* Begin PBXFrameworksBuildPhase section */
		{bp_ios_fw} /* Frameworks */ = {{
			isa = PBXFrameworksBuildPhase;
			buildActionMask = 2147483647;
			files = (
			);
			runOnlyForDeploymentPostprocessing = 0;
		}};
		{bp_macos_fw} /* Frameworks */ = {{
			isa = PBXFrameworksBuildPhase;
			buildActionMask = 2147483647;
			files = (
			);
			runOnlyForDeploymentPostprocessing = 0;
		}};
/* End PBXFrameworksBuildPhase section */

/* Begin PBXGroup section */
		{main_group_uuid} = {{
			isa = PBXGroup;
			children = (
				{apple_group_uuid} /* apple */,
				{products_group_uuid} /* Products */,
			);
			sourceTree = "<group>";
		}};
		{products_group_uuid} /* Products */ = {{
			isa = PBXGroup;
			children = (
				{ref_ios_app} /* DUCAD.app */,
				{ref_macos_app} /* DUCAD.app */,
			);
			name = Products;
			sourceTree = "<group>";
		}};
		{apple_group_uuid} /* apple */ = {{
			isa = PBXGroup;
			children = (
				{ios_group_uuid} /* ios */,
				{macos_group_uuid} /* macos */,
				{ref_xcassets} /* Assets.xcassets */,
				{scripts_group_uuid} /* scripts */,
			);
			path = apple;
			sourceTree = "<group>";
		}};
		{ios_group_uuid} /* ios */ = {{
			isa = PBXGroup;
			children = (
				{lproj_group_uuid} /* Base.lproj */,
				{ref_ios_plist} /* Info.plist */,
				{ref_ios_entitlements} /* DUCAD-iOS.entitlements */,
				{ref_ios_privacy} /* PrivacyInfo.xcprivacy */,
			);
			path = ios;
			sourceTree = "<group>";
		}};
		{lproj_group_uuid} /* Base.lproj */ = {{
			isa = PBXGroup;
			children = (
				{ref_launch_storyboard} /* LaunchScreen.storyboard */,
			);
			path = Base.lproj;
			sourceTree = "<group>";
		}};
		{macos_group_uuid} /* macos */ = {{
			isa = PBXGroup;
			children = (
				{ref_macos_plist} /* Info.plist */,
				{ref_macos_entitlements} /* DUCAD.entitlements */,
			);
			path = macos;
			sourceTree = "<group>";
		}};
		{scripts_group_uuid} /* scripts */ = {{
			isa = PBXGroup;
			children = (
				{ref_build_cargo_sh} /* build_cargo.sh */,
				{ref_generate_assets_sh} /* generate_assets.sh */,
				{ref_publish_xcode_sh} /* publish_xcode.sh */,
			);
			path = scripts;
			sourceTree = "<group>";
		}};
/* End PBXGroup section */

/* Begin PBXNativeTarget section */
		{target_ios_uuid} /* DUCAD-iOS */ = {{
			isa = PBXNativeTarget;
			buildConfigurationList = {cfglist_ios} /* Build configuration list for PBXNativeTarget "DUCAD-iOS" */;
			buildPhases = (
				{bp_ios_cargo} /* Build Cargo (Rust) */,
				{bp_ios_res} /* Resources */,
				{bp_ios_fw} /* Frameworks */,
			);
			buildRules = (
			);
			dependencies = (
			);
			name = "DUCAD-iOS";
			productName = DUCAD;
			productReference = {ref_ios_app} /* DUCAD.app */;
			productType = "com.apple.product-type.application";
		}};
		{target_macos_uuid} /* DUCAD-macOS */ = {{
			isa = PBXNativeTarget;
			buildConfigurationList = {cfglist_macos} /* Build configuration list for PBXNativeTarget "DUCAD-macOS" */;
			buildPhases = (
				{bp_macos_cargo} /* Build Cargo (Rust) */,
				{bp_macos_res} /* Resources */,
				{bp_macos_fw} /* Frameworks */,
			);
			buildRules = (
			);
			dependencies = (
			);
			name = "DUCAD-macOS";
			productName = DUCAD;
			productReference = {ref_macos_app} /* DUCAD.app */;
			productType = "com.apple.product-type.application";
		}};
/* End PBXNativeTarget section */

/* Begin PBXProject section */
		{proj_uuid} /* Project object */ = {{
			isa = PBXProject;
			attributes = {{
				BuildIndependentTargetsInParallel = 1;
				LastUpgradeCheck = 1600;
				TargetAttributes = {{
					{target_ios_uuid} = {{
						CreatedOnToolsVersion = 16.0;
						DevelopmentTeam = YD4J5Z6A4G;
						ProvisioningStyle = Automatic;
					}};
					{target_macos_uuid} = {{
						CreatedOnToolsVersion = 16.0;
						DevelopmentTeam = YD4J5Z6A4G;
						ProvisioningStyle = Automatic;
					}};
				}};
			}};
			buildConfigurationList = {cfglist_proj} /* Build configuration list for PBXProject "DUCAD" */;
			compatibilityVersion = "Xcode 14.0";
			developmentRegion = en;
			hasScannedForEncodings = 0;
			knownRegions = (
				en,
				Base,
			);
			mainGroup = {main_group_uuid};
			productRefGroup = {products_group_uuid} /* Products */;
			projectDirPath = "";
			projectRoot = "";
			targets = (
				{target_ios_uuid} /* DUCAD-iOS */,
				{target_macos_uuid} /* DUCAD-macOS */,
			);
		}};
/* End PBXProject section */

/* Begin PBXResourcesBuildPhase section */
		{bp_ios_res} /* Resources */ = {{
			isa = PBXResourcesBuildPhase;
			buildActionMask = 2147483647;
			files = (
				{bf_ios_xcassets} /* Assets.xcassets in Resources */,
				{bf_ios_launch} /* LaunchScreen.storyboard in Resources */,
				{bf_ios_privacy} /* PrivacyInfo.xcprivacy in Resources */,
			);
			runOnlyForDeploymentPostprocessing = 0;
		}};
		{bp_macos_res} /* Resources */ = {{
			isa = PBXResourcesBuildPhase;
			buildActionMask = 2147483647;
			files = (
				{bf_macos_xcassets} /* Assets.xcassets in Resources */,
			);
			runOnlyForDeploymentPostprocessing = 0;
		}};
/* End PBXResourcesBuildPhase section */

/* Begin PBXShellScriptBuildPhase section */
		{bp_ios_cargo} /* Build Cargo (Rust) */ = {{
			isa = PBXShellScriptBuildPhase;
			alwaysOutOfDate = 1;
			buildActionMask = 2147483647;
			files = (
			);
			inputFileListPaths = (
			);
			inputPaths = (
			);
			name = "Build Cargo (Rust)";
			outputFileListPaths = (
			);
			outputPaths = (
				"$(TARGET_BUILD_DIR)/$(EXECUTABLE_PATH)",
			);
			runOnlyForDeploymentPostprocessing = 0;
			shellPath = /bin/sh;
			shellScript = "\\"${{PROJECT_DIR}}/apple/scripts/build_cargo.sh\\"\\n";
		}};
		{bp_macos_cargo} /* Build Cargo (Rust) */ = {{
			isa = PBXShellScriptBuildPhase;
			alwaysOutOfDate = 1;
			buildActionMask = 2147483647;
			files = (
			);
			inputFileListPaths = (
			);
			inputPaths = (
			);
			name = "Build Cargo (Rust)";
			outputFileListPaths = (
			);
			outputPaths = (
				"$(TARGET_BUILD_DIR)/$(EXECUTABLE_PATH)",
			);
			runOnlyForDeploymentPostprocessing = 0;
			shellPath = /bin/sh;
			shellScript = "\\"${{PROJECT_DIR}}/apple/scripts/build_cargo.sh\\"\\n";
		}};
/* End PBXShellScriptBuildPhase section */

/* Begin XCBuildConfiguration section */
		{cfg_proj_debug} /* Debug */ = {{
			isa = XCBuildConfiguration;
			buildSettings = {{
				ALWAYS_SEARCH_USER_PATHS = NO;
				CLANG_ANALYZER_NONNULL = YES;
				COPY_PHASE_STRIP = NO;
				DEBUG_INFORMATION_FORMAT = "dwarf-with-dsym";
				ENABLE_BITCODE = NO;
				ENABLE_STRICT_OBJC_MSGSEND = YES;
				ENABLE_TESTABILITY = YES;
				GCC_DYNAMIC_NO_PIC = NO;
				GCC_OPTIMIZATION_LEVEL = 0;
				GCC_PREPROCESSOR_DEFINITIONS = (
					"DEBUG=1",
					"$(inherited)",
				);
				MTL_ENABLE_DEBUG_INFO = INCLUDE_SOURCE;
				MTL_FAST_MATH = YES;
				ONLY_ACTIVE_ARCH = YES;
			}};
			name = Debug;
		}};
		{cfg_proj_release} /* Release */ = {{
			isa = XCBuildConfiguration;
			buildSettings = {{
				ALWAYS_SEARCH_USER_PATHS = NO;
				CLANG_ANALYZER_NONNULL = YES;
				COPY_PHASE_STRIP = NO;
				DEBUG_INFORMATION_FORMAT = "dwarf-with-dsym";
				ENABLE_BITCODE = NO;
				ENABLE_NS_ASSERTIONS = NO;
				ENABLE_STRICT_OBJC_MSGSEND = YES;
				GCC_OPTIMIZATION_LEVEL = s;
				MTL_ENABLE_DEBUG_INFO = NO;
				MTL_FAST_MATH = YES;
			}};
			name = Release;
		}};
		{cfg_ios_debug} /* Debug */ = {{
			isa = XCBuildConfiguration;
			buildSettings = {{
				ASSETCATALOG_COMPILER_APPICON_NAME = AppIcon;
				ASSETCATALOG_COMPILER_GLOBAL_ACCENT_COLOR_NAME = AccentColor;
				ASSETCATALOG_COMPILER_INCLUDE_ALL_APPICON_ASSETS = YES;
				CODE_SIGN_ENTITLEMENTS = "apple/ios/DUCAD-iOS.entitlements";
				CODE_SIGN_STYLE = Automatic;
				CURRENT_PROJECT_VERSION = {build_number};
				DEVELOPMENT_TEAM = YD4J5Z6A4G;
				GENERATE_INFOPLIST_FILE = NO;
				INFOPLIST_FILE = apple/ios/Info.plist;
				INFOPLIST_KEY_CFBundleDisplayName = DUCAD;
				INFOPLIST_KEY_LSApplicationCategoryType = "public.app-category.graphics-design";
				IPHONEOS_DEPLOYMENT_TARGET = 15.0;
				LD_RUNPATH_SEARCH_PATHS = (
					"$(inherited)",
					"@executable_path/Frameworks",
				);
				MARKETING_VERSION = {version};
				PRODUCT_BUNDLE_IDENTIFIER = id.ducad.studio;
				PRODUCT_NAME = DUCAD;
				SDKROOT = iphoneos;
				SUPPORTED_PLATFORMS = "iphoneos iphonesimulator";
				SUPPORTS_MACCATALYST = NO;
				SUPPORTS_MAC_DESIGNED_FOR_IPHONE_IPAD = NO;
				SUPPORTS_XR_DESIGNED_FOR_IPHONE_IPAD = NO;
				TARGETED_DEVICE_FAMILY = 2;
			}};
			name = Debug;
		}};
		{cfg_ios_release} /* Release */ = {{
			isa = XCBuildConfiguration;
			buildSettings = {{
				ASSETCATALOG_COMPILER_APPICON_NAME = AppIcon;
				ASSETCATALOG_COMPILER_GLOBAL_ACCENT_COLOR_NAME = AccentColor;
				ASSETCATALOG_COMPILER_INCLUDE_ALL_APPICON_ASSETS = YES;
				CODE_SIGN_ENTITLEMENTS = "apple/ios/DUCAD-iOS.entitlements";
				CODE_SIGN_STYLE = Automatic;
				CURRENT_PROJECT_VERSION = {build_number};
				DEVELOPMENT_TEAM = YD4J5Z6A4G;
				GENERATE_INFOPLIST_FILE = NO;
				INFOPLIST_FILE = apple/ios/Info.plist;
				INFOPLIST_KEY_CFBundleDisplayName = DUCAD;
				INFOPLIST_KEY_LSApplicationCategoryType = "public.app-category.graphics-design";
				IPHONEOS_DEPLOYMENT_TARGET = 15.0;
				LD_RUNPATH_SEARCH_PATHS = (
					"$(inherited)",
					"@executable_path/Frameworks",
				);
				MARKETING_VERSION = {version};
				PRODUCT_BUNDLE_IDENTIFIER = id.ducad.studio;
				PRODUCT_NAME = DUCAD;
				SDKROOT = iphoneos;
				SUPPORTED_PLATFORMS = "iphoneos iphonesimulator";
				SUPPORTS_MACCATALYST = NO;
				SUPPORTS_MAC_DESIGNED_FOR_IPHONE_IPAD = NO;
				SUPPORTS_XR_DESIGNED_FOR_IPHONE_IPAD = NO;
				TARGETED_DEVICE_FAMILY = 2;
			}};
			name = Release;
		}};
		{cfg_macos_debug} /* Debug */ = {{
			isa = XCBuildConfiguration;
			buildSettings = {{
				ASSETCATALOG_COMPILER_APPICON_NAME = AppIcon;
				ASSETCATALOG_COMPILER_GLOBAL_ACCENT_COLOR_NAME = AccentColor;
				ASSETCATALOG_COMPILER_INCLUDE_ALL_APPICON_ASSETS = YES;
				CODE_SIGN_ENTITLEMENTS = apple/macos/DUCAD.entitlements;
				"CODE_SIGN_IDENTITY[sdk=macosx*]" = "Apple Development";
				CODE_SIGN_STYLE = Automatic;
				COMBINE_HIDPI_IMAGES = YES;
				CURRENT_PROJECT_VERSION = {build_number};
				DEVELOPMENT_TEAM = YD4J5Z6A4G;
				ENABLE_HARDENED_RUNTIME = YES;
				GENERATE_INFOPLIST_FILE = NO;
				INFOPLIST_FILE = apple/macos/Info.plist;
				INFOPLIST_KEY_CFBundleDisplayName = DUCAD;
				INFOPLIST_KEY_LSApplicationCategoryType = "public.app-category.graphics-design";
				LD_RUNPATH_SEARCH_PATHS = (
					"$(inherited)",
					"@executable_path/../Frameworks",
				);
				MACOSX_DEPLOYMENT_TARGET = 12.0;
				MARKETING_VERSION = {version};
				PRODUCT_BUNDLE_IDENTIFIER = id.ducad.studio;
				PRODUCT_NAME = DUCAD;
				SDKROOT = macosx;
				SUPPORTED_PLATFORMS = macosx;
				SUPPORTS_MACCATALYST = NO;
				SUPPORTS_MAC_DESIGNED_FOR_IPHONE_IPAD = NO;
			}};
			name = Debug;
		}};
		{cfg_macos_release} /* Release */ = {{
			isa = XCBuildConfiguration;
			buildSettings = {{
				ASSETCATALOG_COMPILER_APPICON_NAME = AppIcon;
				ASSETCATALOG_COMPILER_GLOBAL_ACCENT_COLOR_NAME = AccentColor;
				ASSETCATALOG_COMPILER_INCLUDE_ALL_APPICON_ASSETS = YES;
				CODE_SIGN_ENTITLEMENTS = apple/macos/DUCAD.entitlements;
				"CODE_SIGN_IDENTITY[sdk=macosx*]" = "Apple Development";
				CODE_SIGN_STYLE = Automatic;
				COMBINE_HIDPI_IMAGES = YES;
				CURRENT_PROJECT_VERSION = {build_number};
				DEVELOPMENT_TEAM = YD4J5Z6A4G;
				ENABLE_HARDENED_RUNTIME = YES;
				GENERATE_INFOPLIST_FILE = NO;
				INFOPLIST_FILE = apple/macos/Info.plist;
				INFOPLIST_KEY_CFBundleDisplayName = DUCAD;
				INFOPLIST_KEY_LSApplicationCategoryType = "public.app-category.graphics-design";
				LD_RUNPATH_SEARCH_PATHS = (
					"$(inherited)",
					"@executable_path/../Frameworks",
				);
				MACOSX_DEPLOYMENT_TARGET = 12.0;
				MARKETING_VERSION = {version};
				PRODUCT_BUNDLE_IDENTIFIER = id.ducad.studio;
				PRODUCT_NAME = DUCAD;
				SDKROOT = macosx;
				SUPPORTED_PLATFORMS = macosx;
				SUPPORTS_MACCATALYST = NO;
				SUPPORTS_MAC_DESIGNED_FOR_IPHONE_IPAD = NO;
			}};
			name = Release;
		}};
/* End XCBuildConfiguration section */

/* Begin XCConfigurationList section */
		{cfglist_proj} /* Build configuration list for PBXProject "DUCAD" */ = {{
			isa = XCConfigurationList;
			buildConfigurations = (
				{cfg_proj_debug} /* Debug */,
				{cfg_proj_release} /* Release */,
			);
			defaultConfigurationIsVisible = 0;
			defaultConfigurationName = Release;
		}};
		{cfglist_ios} /* Build configuration list for PBXNativeTarget "DUCAD-iOS" */ = {{
			isa = XCConfigurationList;
			buildConfigurations = (
				{cfg_ios_debug} /* Debug */,
				{cfg_ios_release} /* Release */,
			);
			defaultConfigurationIsVisible = 0;
			defaultConfigurationName = Release;
		}};
		{cfglist_macos} /* Build configuration list for PBXNativeTarget "DUCAD-macOS" */ = {{
			isa = XCConfigurationList;
			buildConfigurations = (
				{cfg_macos_debug} /* Debug */,
				{cfg_macos_release} /* Release */,
			);
			defaultConfigurationIsVisible = 0;
			defaultConfigurationName = Release;
		}};
/* End XCConfigurationList section */

	}};
	rootObject = {proj_uuid} /* Project object */;
}}
"""

    pbxproj_path = os.path.join(xcode_dir, "project.pbxproj")
    with open(pbxproj_path, "w", encoding="utf-8") as f:
        f.write(pbxproj_content)
    print(f"[SUCCESS] Wrote {pbxproj_path}")

    # Shared Scheme for DUCAD-iOS
    scheme_ios_content = f"""<?xml version="1.0" encoding="UTF-8"?>
<Scheme
   LastUpgradeVersion = "1600"
   version = "1.7">
   <BuildAction
      parallelizeBuildables = "YES"
      buildImplicitDependencies = "YES">
      <BuildActionEntries>
         <BuildActionEntry
            buildForTesting = "YES"
            buildForRunning = "YES"
            buildForProfiling = "YES"
            buildForArchiving = "YES"
            buildForAnalyzing = "YES">
            <BuildableReference
               BuildableIdentifier = "primary"
               BlueprintIdentifier = "{target_ios_uuid}"
               BuildableName = "DUCAD.app"
               BlueprintName = "DUCAD-iOS"
               ReferencedContainer = "container:DUCAD.xcodeproj">
            </BuildableReference>
         </BuildActionEntry>
      </BuildActionEntries>
   </BuildAction>
   <TestAction
      buildConfiguration = "Debug"
      selectedDebuggerIdentifier = "Xcode.DebuggerFoundation.Debugger.LLDB"
      selectedLauncherIdentifier = "Xcode.DebuggerFoundation.Launcher.LLDB"
      shouldUseLaunchSchemeArgsEnv = "YES">
      <Testables>
      </Testables>
   </TestAction>
   <LaunchAction
      buildConfiguration = "Release"
      selectedDebuggerIdentifier = ""
      selectedLauncherIdentifier = "Xcode.IDEFoundation.Launcher.PosixSpawn"
      launchStyle = "0"
      useCustomWorkingDirectory = "NO"
      ignoresPersistentStateOnLaunch = "NO"
      debugDocumentVersioning = "YES"
      debugServiceExtension = "internal"
      allowLocationSimulation = "YES">
      <BuildableProductRunnable
         runnableDebuggingMode = "0">
         <BuildableReference
            BuildableIdentifier = "primary"
            BlueprintIdentifier = "{target_ios_uuid}"
            BuildableName = "DUCAD.app"
            BlueprintName = "DUCAD-iOS"
            ReferencedContainer = "container:DUCAD.xcodeproj">
         </BuildableReference>
      </BuildableProductRunnable>
   </LaunchAction>
   <ProfileAction
      buildConfiguration = "Release"
      shouldUseLaunchSchemeArgsEnv = "YES"
      savedToolIdentifier = ""
      useCustomWorkingDirectory = "NO"
      debugDocumentVersioning = "YES">
      <BuildableProductRunnable
         runnableDebuggingMode = "0">
         <BuildableReference
            BuildableIdentifier = "primary"
            BlueprintIdentifier = "{target_ios_uuid}"
            BuildableName = "DUCAD.app"
            BlueprintName = "DUCAD-iOS"
            ReferencedContainer = "container:DUCAD.xcodeproj">
         </BuildableReference>
      </BuildableProductRunnable>
   </ProfileAction>
   <AnalyzeAction
      buildConfiguration = "Debug">
   </AnalyzeAction>
   <ArchiveAction
      buildConfiguration = "Release"
      revealArchiveInOrganizer = "YES">
   </ArchiveAction>
</Scheme>
"""
    scheme_ios_path = os.path.join(schemes_dir, "DUCAD-iOS.xcscheme")
    with open(scheme_ios_path, "w", encoding="utf-8") as f:
        f.write(scheme_ios_content)
    print(f"[SUCCESS] Wrote {scheme_ios_path}")

    # Shared Scheme for DUCAD-macOS
    scheme_macos_content = f"""<?xml version="1.0" encoding="UTF-8"?>
<Scheme
   LastUpgradeVersion = "1600"
   version = "1.7">
   <BuildAction
      parallelizeBuildables = "YES"
      buildImplicitDependencies = "YES">
      <BuildActionEntries>
         <BuildActionEntry
            buildForTesting = "YES"
            buildForRunning = "YES"
            buildForProfiling = "YES"
            buildForArchiving = "YES"
            buildForAnalyzing = "YES">
            <BuildableReference
               BuildableIdentifier = "primary"
               BlueprintIdentifier = "{target_macos_uuid}"
               BuildableName = "DUCAD.app"
               BlueprintName = "DUCAD-macOS"
               ReferencedContainer = "container:DUCAD.xcodeproj">
            </BuildableReference>
         </BuildActionEntry>
      </BuildActionEntries>
   </BuildAction>
   <TestAction
      buildConfiguration = "Debug"
      selectedDebuggerIdentifier = "Xcode.DebuggerFoundation.Debugger.LLDB"
      selectedLauncherIdentifier = "Xcode.DebuggerFoundation.Launcher.LLDB"
      shouldUseLaunchSchemeArgsEnv = "YES">
      <Testables>
      </Testables>
   </TestAction>
   <LaunchAction
      buildConfiguration = "Release"
      selectedDebuggerIdentifier = ""
      selectedLauncherIdentifier = "Xcode.IDEFoundation.Launcher.PosixSpawn"
      launchStyle = "0"
      useCustomWorkingDirectory = "NO"
      ignoresPersistentStateOnLaunch = "NO"
      debugDocumentVersioning = "YES"
      debugServiceExtension = "internal"
      allowLocationSimulation = "YES">
      <BuildableProductRunnable
         runnableDebuggingMode = "0">
         <BuildableReference
            BuildableIdentifier = "primary"
            BlueprintIdentifier = "{target_macos_uuid}"
            BuildableName = "DUCAD.app"
            BlueprintName = "DUCAD-macOS"
            ReferencedContainer = "container:DUCAD.xcodeproj">
         </BuildableReference>
      </BuildableProductRunnable>
   </LaunchAction>
   <ProfileAction
      buildConfiguration = "Release"
      shouldUseLaunchSchemeArgsEnv = "YES"
      savedToolIdentifier = ""
      useCustomWorkingDirectory = "NO"
      debugDocumentVersioning = "YES">
      <BuildableProductRunnable
         runnableDebuggingMode = "0">
         <BuildableReference
            BuildableIdentifier = "primary"
            BlueprintIdentifier = "{target_macos_uuid}"
            BuildableName = "DUCAD.app"
            BlueprintName = "DUCAD-macOS"
            ReferencedContainer = "container:DUCAD.xcodeproj">
         </BuildableReference>
      </BuildableProductRunnable>
   </ProfileAction>
   <AnalyzeAction
      buildConfiguration = "Debug">
   </AnalyzeAction>
   <ArchiveAction
      buildConfiguration = "Release"
      revealArchiveInOrganizer = "YES">
   </ArchiveAction>
</Scheme>
"""
    scheme_macos_path = os.path.join(schemes_dir, "DUCAD-macOS.xcscheme")
    with open(scheme_macos_path, "w", encoding="utf-8") as f:
        f.write(scheme_macos_content)
    print(f"[SUCCESS] Wrote {scheme_macos_path}")

def normalized(path):
    """Isi berkas tanpa nilai versi, untuk membandingkan struktur proyek."""
    with open(path, "r", encoding="utf-8") as f:
        text = f.read()
    return re.sub(r"(MARKETING_VERSION|CURRENT_PROJECT_VERSION) = [^;]*;", r"\1 = X;", text)


def check(editor_dir, xcode_dir):
    """Gagal bila DUCAD.xcodeproj di repo berbeda dari keluaran generator."""
    stale = []
    with tempfile.TemporaryDirectory() as tmp:
        generate(editor_dir, tmp)
        for rel in (
            "project.pbxproj",
            "xcshareddata/xcschemes/DUCAD-iOS.xcscheme",
            "xcshareddata/xcschemes/DUCAD-macOS.xcscheme",
        ):
            if normalized(os.path.join(tmp, rel)) != normalized(os.path.join(xcode_dir, rel)):
                stale.append(rel)
    for rel in stale:
        print(f"[ERROR] DUCAD.xcodeproj/{rel} berbeda dari generate_project.py", file=sys.stderr)
    return 1 if stale else 0


def main():
    editor_dir = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    xcode_dir = os.path.join(editor_dir, "DUCAD.xcodeproj")
    if "--check" in sys.argv[1:]:
        return check(editor_dir, xcode_dir)
    generate(editor_dir, xcode_dir)
    return 0


if __name__ == "__main__":
    sys.exit(main())
