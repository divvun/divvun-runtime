package no.divvun.runtime;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.Optional;

// [spec:drt:def:mobile.notices.list]
/**
 * Something this library holds that has a licence, for an app to show: each
 * library linked into it, or that it depends on, with the licence it is used
 * under and its text. Most of those licences ask that their text go with the
 * app.
 */
public final class Notice {
    private final String name;
    private final Optional<String> version;
    private final String licence;
    private final Optional<String> url;
    private final String text;

    private Notice(Fields fields) {
        name = fields.get("name").string();
        version = fields.get("version").optionalString();
        licence = fields.get("licence").string();
        url = fields.get("url").optionalString();
        text = fields.get("text").string();
    }

    /**
     * Every notice of the library, by name. They are read from the Java
     * resource {@code /no/divvun/runtime/notices.json}.
     *
     * @return the notices
     * @throws DivvunRuntimeException if the resource is missing, as when an
     *     app's packaging options leave it out
     */
    public static List<Notice> all() {
        ByteArrayOutputStream json = new ByteArrayOutputStream();
        try (InputStream in = Notice.class.getResourceAsStream("/no/divvun/runtime/notices.json")) {
            if (in == null) {
                throw new DivvunRuntimeException("the app has no /no/divvun/runtime/notices.json");
            }
            byte[] buffer = new byte[16384];
            for (int n = in.read(buffer); n >= 0; n = in.read(buffer)) {
                json.write(buffer, 0, n);
            }
        } catch (IOException e) {
            throw new DivvunRuntimeException("the notices do not read: " + e.getMessage(), e);
        }
        List<Notice> notices = new ArrayList<>();
        for (Fields notice : Fields.of(json.toByteArray()).list()) {
            notices.add(new Notice(notice));
        }
        return notices;
    }

    /**
     * The library's name.
     *
     * @return the name
     */
    public String name() {
        return name;
    }

    /**
     * The library's version.
     *
     * @return the version, or nothing for a part that has none of its own
     */
    public Optional<String> version() {
        return version;
    }

    /**
     * The licence the library is used under.
     *
     * @return an SPDX expression such as {@code MIT}, or
     *     {@code public domain}
     */
    public String licence() {
        return licence;
    }

    /**
     * Where the library comes from.
     *
     * @return its address, if it gives one
     */
    public Optional<String> url() {
        return url;
    }

    /**
     * The licence's text.
     *
     * @return the text, with its line breaks
     */
    public String text() {
        return text;
    }
}
