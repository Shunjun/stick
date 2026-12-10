# Run after tauri ios init on the Mac that builds and signs the app.
require 'yaml'
require 'fileutils'

apple = File.expand_path('../gen/apple', __dir__)
path = File.join(apple, 'project.yml')
project = YAML.safe_load(File.read(path), aliases: true)
name, app = project.fetch('targets').find { |_, target| target['type'] == 'application' }
raise "Generated application target missing" unless name
group = ['group.io.stickclip.app']
extension = 'StickShare'
directory = File.join(apple, extension)
FileUtils.mkdir_p(directory)
FileUtils.cp(File.join(__dir__, 'ios/ShareViewController.swift'), directory)
icons = Dir[File.expand_path('../icons/ios/*.png', __dir__)]
FileUtils.cp(icons, File.join(apple, 'Assets.xcassets/AppIcon.appiconset'))
(app['entitlements']['properties'] ||= {})['com.apple.security.application-groups'] = group
info = app.fetch('info').fetch('properties')
info['NSLocalNetworkUsageDescription'] = 'Stick discovers paired devices and exchanges clipboard text on your local network.'
info['NSBonjourServices'] = ['_stick-v1._tcp']
app.fetch('dependencies').reject! { |dep| dep['target'] == extension }
app['dependencies'] << { 'target' => extension, 'embed' => true }
project['targets'][extension] = {
  'type' => 'app-extension', 'platform' => 'iOS', 'deploymentTarget' => '14.0',
  'sources' => [{ 'path' => extension, 'excludes' => ['*.entitlements', 'Info.plist'] }],
  'entitlements' => { 'path' => "#{extension}/Share.entitlements", 'properties' => { 'com.apple.security.application-groups' => group } },
  'info' => { 'path' => "#{extension}/Info.plist", 'properties' => {
    'CFBundleDisplayName' => 'Stick', 'CFBundleVersion' => info.fetch('CFBundleVersion'),
    'CFBundleShortVersionString' => info.fetch('CFBundleShortVersionString'),
    'NSExtension' => { 'NSExtensionPointIdentifier' => 'com.apple.share-services',
      'NSExtensionPrincipalClass' => '$(PRODUCT_MODULE_NAME).ShareViewController',
      'NSExtensionAttributes' => { 'NSExtensionActivationRule' => {
        'NSExtensionActivationSupportsText' => true, 'NSExtensionActivationSupportsWebURLWithMaxCount' => 1
      } }
    }
  } },
  'settings' => { 'groups' => ['app'], 'base' => {
    'PRODUCT_NAME' => extension, 'PRODUCT_BUNDLE_IDENTIFIER' => 'io.stickclip.app.share',
    'SWIFT_VERSION' => '5.0', 'SKIP_INSTALL' => 'YES', 'APPLICATION_EXTENSION_API_ONLY' => 'YES'
  } }
}
File.write(path, YAML.dump(project))
Dir.chdir(apple) { abort 'xcodegen failed' unless system('xcodegen', 'generate') }
