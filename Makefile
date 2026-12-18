PREFIX ?= /usr/local
BINDIR ?= $(PREFIX)/bin
DATADIR ?= $(PREFIX)/share
DESTDIR ?=

APP_ID = dev.samsterzero.mind

.PHONY: build install uninstall

build:
	cargo build --release

install: build
	install -Dm755 target/release/mind \
		$(DESTDIR)$(BINDIR)/mind

	install -Dm644 data/$(APP_ID).desktop \
		$(DESTDIR)$(DATADIR)/applications/$(APP_ID).desktop

	install -Dm644 data/$(APP_ID).metainfo.xml \
		$(DESTDIR)$(DATADIR)/metainfo/$(APP_ID).metainfo.xml

	install -Dm644 data/icons/hicolor/scalable/apps/$(APP_ID).svg \
		$(DESTDIR)$(DATADIR)/icons/hicolor/scalable/apps/$(APP_ID).svg

uninstall:
	rm -f $(DESTDIR)$(BINDIR)/mind
	rm -f $(DESTDIR)$(DATADIR)/applications/$(APP_ID).desktop
	rm -f $(DESTDIR)$(DATADIR)/metainfo/$(APP_ID).metainfo.xml
	rm -f $(DESTDIR)$(DATADIR)/icons/hicolor/scalable/apps/$(APP_ID).svg