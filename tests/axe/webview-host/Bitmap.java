package android.graphics;
public class Bitmap {
    public enum Config { ARGB_8888 }
    public int pixel;
    public static Bitmap createBitmap(int[] pixels,int start,int stride,int w,int h,Config config) {
        Bitmap bitmap = new Bitmap();
        bitmap.pixel = pixels[start];
        return bitmap;
    }
}
