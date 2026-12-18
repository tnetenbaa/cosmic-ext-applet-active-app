name := 'cosmic-applet-active-app'
appid := 'io.github.example.CosmicAppletActiveApp'
rootdir := ''
prefix := env_var_or_default('PREFIX', '/usr/local')
bin-dst := rootdir + prefix + '/bin/' + name
desktop-dst := rootdir + prefix + '/share/applications/' + appid + '.desktop'

default: build-release

build-debug:
    cargo build

build-release:
    cargo build --release

run:
    cargo run

check:
    cargo clippy --all-features

install: build-release
    install -Dm0755 target/release/{{name}} {{bin-dst}}
    install -Dm0644 data/{{appid}}.desktop {{desktop-dst}}

install-user: build-release
    install -Dm0755 target/release/{{name}} ~/.local/bin/{{name}}
    install -Dm0644 data/{{appid}}.desktop ~/.local/share/applications/{{appid}}.desktop

uninstall:
    rm -f {{bin-dst}} {{desktop-dst}}

uninstall-user:
    rm -f ~/.local/bin/{{name}} ~/.local/share/applications/{{appid}}.desktop
