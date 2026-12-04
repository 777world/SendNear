package com.sendnear.preview;
import android.content.Context;
import android.graphics.*;
import android.view.*;
import android.widget.*;
import android.text.*;
import java.util.Locale;

/** HSV wheel and precise RGB/HEX controls; no bitmap allocation per frame. */
final class AccentEditor extends LinearLayout {
    private int raw; private boolean syncing; private final boolean dark; private final int fg,bg;
    private final Wheel wheel; private final EditText hex; private final SeekBar[] sliders=new SeekBar[4];private final EditText[] values=new EditText[4];private final TextView preview;private final boolean gradient;private ImageView image;private Bitmap bitmap;private TextView imageHint;
    AccentEditor(Context c,int color,boolean dark,int fg,int bg,boolean gradient,Runnable pickImage){super(c);this.gradient=gradient;this.raw=color&0xffffff;this.dark=dark;this.fg=fg;this.bg=bg;setOrientation(VERTICAL);setPadding(dp(12),0,dp(12),0);
        wheel=new Wheel(c);LayoutParams wp=new LayoutParams(-1,dp(176));addView(wheel,wp);
        hex=new EditText(c);hex.setSingleLine(true);hex.setTextColor(fg);hex.setContentDescription("Hexadecimal accent color");hex.setFilters(new InputFilter[]{new InputFilter.LengthFilter(7)});addView(hex);
        hex.addTextChangedListener(new TextWatcher(){public void beforeTextChanged(CharSequence s,int a,int b,int d){}public void onTextChanged(CharSequence s,int a,int before,int count){if(syncing)return;String v=s.toString().replaceFirst("^#","");if(v.matches("[a-fA-F0-9]{6}")){raw=Integer.parseInt(v,16);sync(false);}else hex.setError("Use six hexadecimal digits");}public void afterTextChanged(Editable e){}});
        for(int i=0;i<4;i++){final int index=i;LinearLayout row=new LinearLayout(c);row.setGravity(Gravity.CENTER_VERTICAL);TextView label=new TextView(c);label.setText(new String[]{"R","G","B","Light"}[i]);label.setTextColor(fg);row.addView(label,new LayoutParams(dp(44),-2));
            SeekBar slider=new SeekBar(c);slider.setMax(i==3?100:255);slider.setContentDescription(new String[]{"Red","Green","Blue","Brightness"}[i]);row.addView(slider,new LayoutParams(0,-2,1));sliders[i]=slider;EditText value=new EditText(c);value.setTextColor(fg);value.setTextSize(13);value.setSingleLine(true);value.setInputType(android.text.InputType.TYPE_CLASS_NUMBER);value.setFilters(new InputFilter[]{new InputFilter.LengthFilter(3)});value.setGravity(Gravity.CENTER);value.setContentDescription(new String[]{"Red value","Green value","Blue value","Brightness value"}[i]);row.addView(value,new LayoutParams(dp(52),dp(44)));values[i]=value;
            value.addTextChangedListener(new TextWatcher(){public void beforeTextChanged(CharSequence s,int a,int b,int d){}public void afterTextChanged(Editable e){}public void onTextChanged(CharSequence s,int a,int before,int count){if(syncing)return;try{int n=Integer.parseInt(s.toString());if(n<0||n>(index==3?100:255))throw new NumberFormatException();if(index==3){float[] hsv=new float[3];Color.colorToHSV(raw|0xff000000,hsv);hsv[2]=n/100f;raw=Color.HSVToColor(hsv)&0xffffff;}else{int shift=16-index*8;raw=(raw&~(255<<shift))|(n<<shift);}value.setError(null);sync(true,index);}catch(NumberFormatException ex){value.setError(index==3?"Use 0-100":"Use 0-255");}}});
            slider.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener(){public void onProgressChanged(SeekBar v,int n,boolean user){if(syncing||!user)return;if(index==3){float[] hsv=new float[3];Color.colorToHSV(raw|0xff000000,hsv);hsv[2]=n/100f;raw=Color.HSVToColor(hsv)&0xffffff;}else{int shift=16-index*8;raw=(raw&~(255<<shift))|(n<<shift);}sync(true);}public void onStartTrackingTouch(SeekBar v){}public void onStopTrackingTouch(SeekBar v){}});
            addView(row);
        }
        preview=new TextView(c);preview.setGravity(Gravity.CENTER);preview.setPadding(dp(12),dp(12),dp(12),dp(12));preview.setTextSize(14);addView(preview);
        Button choose=new Button(c);choose.setAllCaps(false);choose.setTypeface(Typeface.DEFAULT,Typeface.NORMAL);choose.setTextSize(13);choose.setTextColor(fg);choose.setElevation(0);choose.setStateListAnimator(null);android.graphics.drawable.GradientDrawable buttonBg=new android.graphics.drawable.GradientDrawable();buttonBg.setColor(bg);buttonBg.setCornerRadius(dp(8));buttonBg.setStroke(dp(1),0xff000000|CustomPalette.mix(bg,fg,.16));choose.setBackground(buttonBg);choose.setText("Eyedropper · choose image");choose.setOnClickListener(v->pickImage.run());addView(choose,new LayoutParams(-1,dp(48)));
        imageHint=new TextView(c);imageHint.setTextColor(fg);imageHint.setVisibility(GONE);addView(imageHint);
        image=new ImageView(c);image.setScaleType(ImageView.ScaleType.FIT_CENTER);image.setVisibility(GONE);image.setContentDescription("Tap the selected image to sample a color");addView(image,new LayoutParams(-1,dp(152)));
        image.setOnTouchListener((v,event)->{if(event.getAction()!=MotionEvent.ACTION_DOWN&&event.getAction()!=MotionEvent.ACTION_UP)return true;if(bitmap==null)return false;Matrix inverse=new Matrix();if(!image.getImageMatrix().invert(inverse))return false;float[] p={event.getX(),event.getY()};inverse.mapPoints(p);int x=(int)(p[0]*bitmap.getWidth()/Math.max(1,image.getDrawable().getIntrinsicWidth())),y=(int)(p[1]*bitmap.getHeight()/Math.max(1,image.getDrawable().getIntrinsicHeight()));if(x>=0&&y>=0&&x<bitmap.getWidth()&&y<bitmap.getHeight()){raw=bitmap.getPixel(x,y)&0xffffff;sync(true);}if(event.getAction()==MotionEvent.ACTION_UP)v.performClick();return true;});sync(true);
    }
    void showImage(Bitmap next){releaseImage();bitmap=next;image.setImageBitmap(bitmap);image.setVisibility(VISIBLE);imageHint.setVisibility(VISIBLE);imageHint.setText("Tap any color in the image");}
    void imageError(String text){imageHint.setVisibility(VISIBLE);imageHint.setText(text);}
    void releaseImage(){if(image!=null)image.setImageDrawable(null);if(bitmap!=null){bitmap.recycle();bitmap=null;}}
    private int dp(float x){return Math.round(x*getResources().getDisplayMetrics().density);}
    int color(){String s=hex.getText().toString().replaceFirst("^#","");if(!s.matches("[0-9a-fA-F]{6}")){hex.setError("Use six hexadecimal digits");throw new IllegalArgumentException("Enter a valid HEX color");}for(int i=0;i<4;i++)try{int v=Integer.parseInt(values[i].getText().toString());if(v<0||v>(i==3?100:255))throw new NumberFormatException();}catch(NumberFormatException ex){values[i].setError(i==3?"Use 0-100":"Use 0-255");throw new IllegalArgumentException("Enter valid RGB and brightness values");}return raw;}
    private void sync(boolean updateHex){sync(updateHex,-1);}
    private void sync(boolean updateHex,int skip){syncing=true;if(updateHex)hex.setText(String.format(Locale.ROOT,"#%06X",raw));hex.setError(null);float[] hsv=new float[3];Color.colorToHSV(raw|0xff000000,hsv);
        for(int i=0;i<4;i++){int v=i==3?Math.round(hsv[2]*100):(raw>>(16-i*8))&255;sliders[i].setProgress(v);int tint=0xff000000|CustomPalette.accent(raw,dark);sliders[i].setProgressTintList(android.content.res.ColorStateList.valueOf(tint));sliders[i].setThumbTintList(android.content.res.ColorStateList.valueOf(tint));if(i!=skip){values[i].setText(String.valueOf(v));values[i].setError(null);}}
        int adjusted=CustomPalette.accent(raw,dark);preview.setText("Live preview · "+String.format(Locale.ROOT,"#%06X",adjusted));preview.setTextColor(0xff000000|CustomPalette.ink(adjusted));android.graphics.drawable.GradientDrawable d=new android.graphics.drawable.GradientDrawable(android.graphics.drawable.GradientDrawable.Orientation.TL_BR,new int[]{0xff000000|adjusted,0xff000000|(gradient?CustomPalette.gradientEnd(adjusted,CustomPalette.ink(adjusted)):adjusted)});d.setCornerRadius(dp(10));preview.setBackground(d);wheel.invalidate();syncing=false;
    }
    private final class Wheel extends View {
        final Paint p=new Paint(3);Wheel(Context c){super(c);setContentDescription("Color wheel. Use RGB or HEX controls for precise accessible selection.");setFocusable(true);}
        @Override protected void onDraw(Canvas c){float x=getWidth()/2f,y=getHeight()/2f,r=Math.min(x,y)-dp(10);if(r<=0)return;
            p.setShader(new SweepGradient(x,y,new int[]{Color.RED,Color.YELLOW,Color.GREEN,Color.CYAN,Color.BLUE,Color.MAGENTA,Color.RED},null));p.setStyle(Paint.Style.FILL);c.drawCircle(x,y,r,p);
            p.setShader(new RadialGradient(x,y,r,Color.WHITE,0x00ffffff,Shader.TileMode.CLAMP));c.drawCircle(x,y,r,p);p.setShader(null);
            float[] hsv=new float[3];Color.colorToHSV(raw|0xff000000,hsv);double angle=Math.toRadians(hsv[0]);float cx=x+(float)Math.cos(angle)*r*hsv[1],cy=y+(float)Math.sin(angle)*r*hsv[1];
            p.setColor(Color.BLACK);p.setStyle(Paint.Style.STROKE);p.setStrokeWidth(dp(4));c.drawCircle(cx,cy,dp(7),p);p.setColor(Color.WHITE);p.setStrokeWidth(dp(2));c.drawCircle(cx,cy,dp(7),p);p.setStyle(Paint.Style.FILL);
        }
        @Override public boolean onTouchEvent(android.view.MotionEvent e){if(e.getActionMasked()!=MotionEvent.ACTION_DOWN&&e.getActionMasked()!=MotionEvent.ACTION_MOVE&&e.getActionMasked()!=MotionEvent.ACTION_UP)return false;
            getParent().requestDisallowInterceptTouchEvent(e.getActionMasked()!=MotionEvent.ACTION_UP);float x=e.getX()-getWidth()/2f,y=e.getY()-getHeight()/2f,r=Math.min(getWidth(),getHeight())/2f-dp(10);if(r<=0)return false;
            float[] hsv=new float[3];Color.colorToHSV(raw|0xff000000,hsv);hsv[0]=(float)((Math.toDegrees(Math.atan2(y,x))+360)%360);hsv[1]=Math.min(1,(float)Math.hypot(x,y)/r);if(hsv[2]==0)hsv[2]=1;raw=Color.HSVToColor(hsv)&0xffffff;sync(true);if(e.getActionMasked()==MotionEvent.ACTION_UP)performClick();return true;}
        @Override public boolean performClick(){super.performClick();return true;}
    }
}
