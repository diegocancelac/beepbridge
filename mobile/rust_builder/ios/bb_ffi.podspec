#
# Builds core/bb-ffi (Rust) with cargokit and links it into the app.
Pod::Spec.new do |s|
  s.name             = 'bb_ffi'
  s.version          = '1.0.0'
  s.summary          = 'BeepBridge protocol core for the phone app.'
  s.description      = <<-DESC
Protocol, pairing and crypto of BeepBridge (bb-core), exposed to the Flutter app
through flutter_rust_bridge.
                       DESC
  s.homepage         = 'https://github.com/diegocancelac/beepbridge'
  s.license          = { :type => 'GPL-3.0-only with exception', :file => '../../../LICENSE' }
  s.author           = { 'Diego Cancela' => 'mail@diegocancela.cc' }

  # This will ensure the source files in Classes/ are included in the native
  # builds of apps using this FFI plugin. Podspec does not support relative
  # paths, so Classes contains a forwarder C file that relatively imports
  # `../src/*` so that the C sources can be shared among all target platforms.
  s.source           = { :path => '.' }
  s.source_files = 'Classes/**/*'
  s.dependency 'Flutter'
  s.platform = :ios, '15.0'

  # Flutter.framework does not contain a i386 slice.
  s.pod_target_xcconfig = { 'DEFINES_MODULE' => 'YES', 'EXCLUDED_ARCHS[sdk=iphonesimulator*]' => 'i386' }
  s.swift_version = '5.0'

  s.script_phase = {
    :name => 'Build Rust library',
    # First argument is relative path to the `rust` folder, second is name of rust library
    :script => 'sh "$PODS_TARGET_SRCROOT/../cargokit/build_pod.sh" ../../../core/bb-ffi bb_ffi',
    :execution_position => :before_compile,
    :input_files => ['${BUILT_PRODUCTS_DIR}/cargokit_phony'],
    # Let XCode know that the static library referenced in -force_load below is
    # created by this build step.
    :output_files => ["${BUILT_PRODUCTS_DIR}/libbb_ffi.a"],
  }
  s.pod_target_xcconfig = {
    'DEFINES_MODULE' => 'YES',
    # Flutter.framework does not contain a i386 slice.
    'EXCLUDED_ARCHS[sdk=iphonesimulator*]' => 'i386',
    'OTHER_LDFLAGS' => '-force_load ${BUILT_PRODUCTS_DIR}/libbb_ffi.a',
  }
end