package untether;

import android.app.UiAutomation;
import android.graphics.Rect;
import android.graphics.Bitmap;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.Looper;
import android.os.SystemClock;
import android.util.Base64;
import android.view.InputDevice;
import android.view.InputEvent;
import android.view.KeyCharacterMap;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.accessibility.AccessibilityWindowInfo;
import java.io.BufferedReader;
import java.io.DataOutputStream;
import java.io.InputStreamReader;
import java.lang.reflect.Method;

/**
 * The part of Untether that runs on the phone while a laptop is connected. It is not an app: Android's debugging service starts it, it has
 * no icon, and it ends when the link ends. scrcpy shows and controls the phone; this reads the names of buttons, notices which one was
 * pressed (with the mouse or with a finger on the phone), and presses them again.
 *
 * In, one short line each:  d/m/u/c x y (a touch)   k code   r id (read the screen)   f x y base64 (fill the field there)   n x y (scroll the list there on)   w (watch)   q (stop watching)
 * Out, one line each:       ready   view id SCREEN   screen TIME SCREEN   shot BASE64   click TIME NODE   hold TIME NODE   key CODE   text 0|1 BASE64 NODE   front PACKAGE   ok id   error WORDS
 */
public final class Phone {
  public static void main(String[] args) throws Exception {
    Looper.prepareMainLooper();
    new Hands().run();
    System.exit(0);
  }

  // ------------------------------------------------------------------ touches, keys, text, and reading the screen

  static final class Hands {
    private final DataOutputStream out = new DataOutputStream(new java.io.BufferedOutputStream(System.out, 1 << 16));
    private Object input;
    private Method inject;
    private long downAt;
    private UiAutomation reader;
    private HandlerThread readerThread;

    void run() throws Exception {
      try {
        input = Class.forName("android.hardware.input.InputManagerGlobal").getMethod("getInstance").invoke(null);
      } catch (ReflectiveOperationException older) {
        input = Class.forName("android.hardware.input.InputManager").getMethod("getInstance").invoke(null);
      }
      inject = input.getClass().getMethod("injectInputEvent", InputEvent.class, int.class);
      say("ready");
      BufferedReader in = new BufferedReader(new InputStreamReader(System.in));
      for (String line; (line = in.readLine()) != null; ) {
        try {
          act(line.split(" "));
        } catch (Throwable e) {
          Throwable why = e.getCause() != null ? e.getCause() : e;
          say("error " + String.valueOf(why).replace('\n', ' '));
        }
      }
      closeReader();
    }

    private synchronized void say(String line) throws Exception {
      out.write((line + "\n").getBytes("UTF-8"));
      out.flush();
    }

    private void act(String[] a) throws Exception {
      switch (a[0]) {
        case "d": downAt = SystemClock.uptimeMillis(); touch(MotionEvent.ACTION_DOWN, a, 1); break;
        case "m": touch(MotionEvent.ACTION_MOVE, a, 1); break;
        case "u": touch(MotionEvent.ACTION_UP, a, 0); break;
        case "c": touch(MotionEvent.ACTION_CANCEL, a, 0); break;
        case "k":
          key(Integer.parseInt(a[1]));
          // told after the presses that came before it, so the steps stay in order
          if (watching) later.post(() -> { try { say("key " + a[1]); } catch (Exception gone) { } });
          break;
        case "r": say("view " + a[1] + " " + read()); break;
        case "f": say("ok " + fill(Integer.parseInt(a[1]), Integer.parseInt(a[2]), new String(Base64.decode(a.length > 3 ? a[3] : "", Base64.DEFAULT), "UTF-8"))); break;
        case "n": say("ok " + onward(Integer.parseInt(a[1]), Integer.parseInt(a[2]))); break;
        case "w": watch(true); break;
        case "q": watch(false); break;
        default:
      }
    }

    private void send(InputEvent e) throws Exception {
      if (!Boolean.TRUE.equals(inject.invoke(input, e, 0))) throw new SecurityException("INJECT_EVENTS: the phone refused the touch");
    }

    private void touch(int action, String[] a, float pressure) throws Exception {
      MotionEvent.PointerProperties p = new MotionEvent.PointerProperties();
      p.id = 0;
      p.toolType = MotionEvent.TOOL_TYPE_FINGER;
      MotionEvent.PointerCoords c = new MotionEvent.PointerCoords();
      c.x = Float.parseFloat(a[1]);
      c.y = Float.parseFloat(a[2]);
      c.pressure = pressure;
      c.size = 1;
      MotionEvent e = MotionEvent.obtain(downAt, SystemClock.uptimeMillis(), action, 1, new MotionEvent.PointerProperties[] {p}, new MotionEvent.PointerCoords[] {c}, 0, 0, 1, 1, 0, 0, InputDevice.SOURCE_TOUCHSCREEN, 0);
      send(e);
      e.recycle();
    }

    private void key(int code) throws Exception {
      long now = SystemClock.uptimeMillis();
      for (int action : new int[] {KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP}) send(new KeyEvent(now, now, action, code, 0, 0, KeyCharacterMap.VIRTUAL_KEYBOARD, 0, 0, InputDevice.SOURCE_KEYBOARD));
    }

    // ---- watching: which button is pressed, on any screen

    private boolean watching;
    private Handler later;
    // the last two pictures and when they were taken: a press belongs to the newest one from before it
    private String shot = "", shotBefore = "";
    private long shotAt, shotBeforeAt;
    private final Runnable settled = () -> {
      try {
        if (!watching) return;
        long at = SystemClock.uptimeMillis();
        String now = read();
        if (now.isEmpty()) {
          again();
          return;
        }
        // a picture of the screen as it is before the next press; never of one that asks for a password
        shotBefore = shot;
        shotBeforeAt = shotAt;
        shot = now.contains("password=\"true\"") ? "" : picture();
        shotAt = SystemClock.uptimeMillis();
        say("screen " + at + " " + now);
      } catch (Throwable e) {
        again(); // the screen is changing
      }
    };

    private void again() {
      later.removeCallbacks(this.settled);
      later.postDelayed(this.settled, 250);
    }

    private void watch(boolean on) throws Exception {
      watching = on;
      if (!on) {
        if (reader != null) reader.setOnAccessibilityEventListener(null);
        shot = shotBefore = "";
        return;
      }
      openReader();
      later = new Handler(readerThread.getLooper());
      reader.setOnAccessibilityEventListener(e -> {
        try {
          noticed(e);
        } catch (Throwable odd) {
          // one unreadable event must not end the recording
        }
      });
      later.post(settled);
    }

    private void noticed(AccessibilityEvent e) throws Exception {
      if (!watching) return;
      int kind = e.getEventType();
      if (kind == AccessibilityEvent.TYPE_VIEW_CLICKED || kind == AccessibilityEvent.TYPE_VIEW_LONG_CLICKED) {
        String then = shotAt <= e.getEventTime() ? shot : shotBeforeAt <= e.getEventTime() ? shotBefore : "";
        if (!then.isEmpty()) say("shot " + then);
        say((kind == AccessibilityEvent.TYPE_VIEW_CLICKED ? "click " : "hold ") + e.getEventTime() + " " + source(e));
      } else if (kind == AccessibilityEvent.TYPE_VIEW_TEXT_CHANGED) {
        String text = e.isPassword() || e.getText().isEmpty() ? "" : String.valueOf(e.getText().get(0));
        say("text " + (e.isPassword() ? 1 : 0) + " " + Base64.encodeToString(text.getBytes("UTF-8"), Base64.NO_WRAP) + " " + source(e));
        return; // typing does not need a new picture for every letter
      } else if (kind == AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED) {
        AccessibilityNodeInfo root = reader.getRootInActiveWindow();
        if (root != null) say("front " + root.getPackageName());
      }
      later.removeCallbacks(settled);
      later.postDelayed(settled, 180);
    }

    /** The pressed thing. When its screen is already gone, what the message itself says about it. */
    private String source(AccessibilityEvent e) {
      StringBuilder b = new StringBuilder();
      AccessibilityNodeInfo n = e.getSource();
      if (n != null) {
        node(n, b, 0);
        return b.toString();
      }
      b.append("<node");
      attr(b, "text", e.isPassword() || e.getText().isEmpty() ? "" : e.getText().get(0));
      attr(b, "class", e.getClassName());
      attr(b, "package", e.getPackageName());
      attr(b, "content-desc", e.getContentDescription());
      attr(b, "clickable", "true");
      attr(b, "enabled", "true");
      attr(b, "bounds", "[0,0][0,0]");
      return b.append("></node>").toString();
    }

    private String picture() {
      Bitmap full = reader.takeScreenshot();
      if (full == null) return "";
      Bitmap soft = full.copy(Bitmap.Config.ARGB_8888, false);
      float k = Math.min(1f, 900f / Math.max(soft.getWidth(), soft.getHeight()));
      Bitmap small = Bitmap.createScaledBitmap(soft, Math.round(soft.getWidth() * k), Math.round(soft.getHeight() * k), true);
      java.io.ByteArrayOutputStream jpg = new java.io.ByteArrayOutputStream();
      small.compress(Bitmap.CompressFormat.JPEG, 72, jpg);
      return Base64.encodeToString(jpg.toByteArray(), Base64.NO_WRAP);
    }

    // ---- playing: things a touch cannot do well

    private static AccessibilityNodeInfo at(AccessibilityNodeInfo n, int x, int y, boolean list) {
      if (n == null || !n.isVisibleToUser()) return null;
      Rect r = new Rect();
      n.getBoundsInScreen(r);
      if (!r.contains(x, y)) return null;
      for (int i = n.getChildCount() - 1; i >= 0; i--) {
        AccessibilityNodeInfo hit = at(n.getChild(i), x, y, list);
        if (hit != null) return hit;
      }
      return (list ? n.isScrollable() : n.isEditable()) ? n : null;
    }

    /** Puts text in the field at this place, in any language. Not into a password field. */
    private boolean fill(int x, int y, String text) throws Exception {
      openReader();
      AccessibilityNodeInfo n = at(reader.getRootInActiveWindow(), x, y, false);
      if (n == null || n.isPassword()) return false;
      Bundle b = new Bundle();
      b.putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text);
      return n.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, b);
    }

    /** Scrolls the list at this place one page on; false at its end. */
    private boolean onward(int x, int y) throws Exception {
      openReader();
      AccessibilityNodeInfo n = at(reader.getRootInActiveWindow(), x, y, true);
      return n != null && n.performAction(AccessibilityNodeInfo.ACTION_SCROLL_FORWARD);
    }

    // Android's reader for tests and for people who use a screen reader. Opened only when a routine needs it, and it leaves a real screen reader on.
    private synchronized void openReader() throws Exception {
      if (reader != null) return;
      readerThread = new HandlerThread("reader");
      readerThread.start();
      Class<?> link = Class.forName("android.app.UiAutomationConnection");
      reader = (UiAutomation) UiAutomation.class.getDeclaredConstructor(Looper.class, Class.forName("android.app.IUiAutomationConnection")).newInstance(readerThread.getLooper(), link.getDeclaredConstructor().newInstance());
      UiAutomation.class.getMethod("connect", int.class).invoke(reader, UiAutomation.FLAG_DONT_SUPPRESS_ACCESSIBILITY_SERVICES);
      android.accessibilityservice.AccessibilityServiceInfo info = reader.getServiceInfo();
      info.flags |= android.accessibilityservice.AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS | android.accessibilityservice.AccessibilityServiceInfo.FLAG_REPORT_VIEW_IDS;
      reader.setServiceInfo(info);
    }

    private void closeReader() {
      if (reader == null) return;
      try {
        UiAutomation.class.getMethod("disconnect").invoke(reader);
      } catch (Throwable gone) {
        // the phone closed it
      }
      readerThread.quit();
      reader = null;
    }

    /** One line, in the form `uiautomator dump` uses, so the laptop reads both the same way. */
    private synchronized String read() throws Exception {
      openReader();
      try {
        UiAutomation.class.getMethod("clearCache").invoke(reader); // (Android 14 and newer)
      } catch (NoSuchMethodException older) {
        // older versions keep it up to date by themselves
      }
      AccessibilityNodeInfo root = reader.getRootInActiveWindow();
      for (int i = 0; root == null && i < 10; i++) {
        Thread.sleep(50);
        root = reader.getRootInActiveWindow();
      }
      if (root == null) return "";
      StringBuilder b = new StringBuilder(1 << 15);
      node(root, b, 0);
      Rect keyboard = new Rect();
      for (AccessibilityWindowInfo w : reader.getWindows()) if (w.getType() == AccessibilityWindowInfo.TYPE_INPUT_METHOD) w.getBoundsInScreen(keyboard);
      b.append(" mInputShown=").append(keyboard.height() > 100).append(" keyboardTop=").append(keyboard.top);
      b.append(" mCurrentFocus= ").append(root.getPackageName()).append("/");
      return b.toString();
    }

    private static void attr(StringBuilder b, String name, CharSequence value) {
      b.append(' ').append(name).append("=\"");
      if (value != null) for (int i = 0; i < Math.min(value.length(), 300); i++) {
        char c = value.charAt(i);
        if (c == '&') b.append("&amp;");
        else if (c == '"') b.append("&quot;");
        else if (c == '<') b.append("&lt;");
        else if (c == '>') b.append("&gt;");
        else b.append(c < ' ' || c == '\u2028' || c == '\u2029' ? ' ' : c);
      }
      b.append('"');
    }

    private void node(AccessibilityNodeInfo n, StringBuilder b, int depth) {
      b.append("<node");
      boolean field = n.isEditable() || n.isPassword();
      attr(b, "text", field ? "" : n.getText()); // what is typed in a field never leaves the phone here
      attr(b, "resource-id", n.getViewIdResourceName());
      attr(b, "class", n.isEditable() ? "android.widget.EditText" : n.getClassName());
      attr(b, "package", n.getPackageName());
      attr(b, "content-desc", n.getContentDescription());
      attr(b, "checkable", String.valueOf(n.isCheckable()));
      attr(b, "clickable", String.valueOf(n.isClickable()));
      attr(b, "enabled", String.valueOf(n.isEnabled()));
      attr(b, "focused", String.valueOf(n.isFocused()));
      attr(b, "long-clickable", String.valueOf(n.isLongClickable()));
      attr(b, "password", String.valueOf(n.isPassword()));
      attr(b, "scrollable", String.valueOf(n.isScrollable()));
      Rect r = new Rect();
      n.getBoundsInScreen(r);
      attr(b, "bounds", "[" + r.left + "," + r.top + "][" + r.right + "," + r.bottom + "]");
      b.append('>');
      if (depth < 60) for (int i = 0; i < n.getChildCount(); i++) {
        AccessibilityNodeInfo kid = n.getChild(i);
        if (kid != null && kid.isVisibleToUser()) node(kid, b, depth + 1);
      }
      b.append("</node>");
    }
  }
}
